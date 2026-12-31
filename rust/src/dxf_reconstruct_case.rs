//! One owner case directory to an isolated, checkpointed native candidate and IFC.
//! Stage outputs are immutable; a resumed case reuses completed artifacts.
use crate::{
    reference_runner::digest_file,
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn raw(v: &Value) -> Result<Vec<u8>> {
    serde_json::to_vec(v).map_err(|_| bad("case encoding"))
}
fn read(p: &Path) -> Result<Value> {
    serde_json::from_reader(std::io::BufReader::new(
        fs::File::open(p).map_err(|_| bad("case receipt read"))?,
    ))
    .map_err(|_| bad("case receipt JSON"))
}
fn pin(p: &Path) -> Result<String> {
    digest_file(p, u64::MAX)
}
fn path(v: &Value) -> Result<PathBuf> {
    v.as_str()
        .map(PathBuf::from)
        .ok_or_else(|| bad("case receipt path missing"))
}
fn s(v: &Value) -> Result<&str> {
    v.as_str().ok_or_else(|| bad("case receipt string missing"))
}
fn record(p: &Path, v: &Value) -> Result<()> {
    use std::io::Write;
    let temp = p.with_extension("pending");
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)
        .map_err(|_| bad("case publication already pending"))?;
    f.write_all(&raw(v)?)
        .and_then(|_| f.sync_all())
        .map_err(|_| bad("case publication write"))?;
    drop(f);
    fs::rename(&temp, p).map_err(|_| bad("case publication rename"))
}
struct Run {
    root: PathBuf,
    rows: Vec<Value>,
    design_confirmation_notices: Vec<Value>,
    source_resolution_mode: crate::source_resolution_policy::SourceResolutionMode,
    source_assumptions: Vec<Value>,
    registration_selection: Option<Value>,
    reused: usize,
    stop_after: Option<String>,
    paused: bool,
    native: PathBuf,
    native_sha: String,
}
impl Run {
    // A component receipt is already read and verified by step(), including
    // on continuation. Preserve its source fields; this is a notice, not an
    // owner approval or a native correction.
    fn collect_design_notices(&mut self, stage: &str, receipt: &Value) {
        for assumption in receipt["source_assumptions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| v.is_object())
        {
            let mut assumption = assumption.clone();
            assumption["source_stage"] = json!(stage);
            self.source_assumptions.push(assumption);
        }
        if receipt["schema"] != "tomoai.dxf-component-draft/1" {
            return;
        }
        for notice in receipt["design_confirmation_notices"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|n| n.is_object())
        {
            let mut notice = notice.clone();
            if notice["confirmation_required"].is_null() {
                notice["confirmation_required"] =
                    json!(notice["requires_architect_confirmation"] == true);
            }
            if !notice["notice"].is_string() {
                notice["notice"] = json!(match notice["kind"].as_str() {
                    Some("adjustable_window_sill_concept") => format!(
                        "Window sill elevation is unresolved in the source. Proposed adjustable sill: {} mm; confirm before engineering use.",
                        notice["nominal_sill_mm"]
                    ),
                    Some("explicit_adjustable_nominal_alignment_proposal") =>
                        "The proposed nominal source alignment is unverified; confirm before engineering use.".to_owned(),
                    Some("opening_and_prior_structural_material_clash") =>
                        "The source opening candidate conflicts with retained structural material. Review both; neither a drawing inconsistency nor an AI error has been verified.".to_owned(),
                    _ => "Review the retained source evidence and proposed values before applying.".to_owned(),
                });
            }
            notice["source_stage"] = json!(stage);
            self.design_confirmation_notices.push(notice);
        }
    }

    fn step(
        &mut self,
        id: &str,
        leaf: &str,
        f: impl FnOnce(&Path) -> Result<Value>,
    ) -> Result<Option<(Value, PathBuf)>> {
        self.step_impl(id, leaf, |out| f(out).map(|value| (value, None)))
    }
    fn step_published(
        &mut self,
        id: &str,
        leaf: &str,
        f: impl FnOnce(&Path) -> Result<(Value, String)>,
    ) -> Result<Option<(Value, PathBuf)>> {
        self.step_impl(id, leaf, |out| {
            f(out).map(|(value, pin)| (value, Some(pin)))
        })
    }
    fn step_impl(
        &mut self,
        id: &str,
        leaf: &str,
        f: impl FnOnce(&Path) -> Result<(Value, Option<String>)>,
    ) -> Result<Option<(Value, PathBuf)>> {
        if self.paused {
            return Ok(None);
        }
        let dir = self.root.join(id);
        let marker = self.root.join(format!("{id}.json"));
        let artifact = dir.join(leaf);
        if marker.exists() {
            let row = read(&marker)?;
            if row["stage"] != id {
                return Err(bad("case stage identity differs"));
            }
            if row["state"] == "completed" {
                if pin(&artifact)? != s(&row["receipt_sha256"])? {
                    return Err(bad("case stage receipt changed"));
                }
                let receipt = read(&artifact)?;
                self.collect_design_notices(id, &receipt);
                self.rows.push(row);
                self.reused += 1;
                // A verified retained receipt reaches the same pause boundary
                // as a newly completed stage; a replay must not advance it.
                self.paused = self.stop_after.as_deref() == Some(id);
                return Ok(Some((receipt, artifact)));
            }
            self.rows.push(row);
            self.reused += 1;
            return Ok(None);
        }
        // A process may have generated real artifacts but not committed the stage.
        // Do not overwrite or treat an uncommitted native operation as accepted.
        if dir.exists() {
            self.rows
                .push(json!({"stage":id,"state":"interrupted_uncommitted","path":dir}));
            return Ok(None);
        }
        let outcome = f(&dir);
        match outcome {
            Ok((value, published_pin)) if artifact.is_file() => {
                // These explicit in-process producers return the exact DTO and
                // SHA of the bytes they just published. Other producers and
                // resumed stages keep reading and verifying the actual file.
                let (receipt, receipt_pin) = match published_pin {
                    Some(pin) => (value, pin),
                    None => (read(&artifact)?, pin(&artifact)?),
                };
                let row = json!({"stage":id,"state":"completed","receipt_path":artifact,"receipt_sha256":receipt_pin,"receipt_state":receipt["state"],"native_geometry_written":receipt["native_geometry_written"],"unresolved_candidate_count":receipt["unresolved_component_candidates"].as_array().map(Vec::len)});
                record(&marker, &row)?;
                self.collect_design_notices(id, &receipt);
                self.rows.push(row);
                if self.stop_after.as_deref() == Some(id) {
                    self.paused = true;
                }
                Ok(Some((receipt, artifact)))
            }
            Ok((v, _)) => {
                let row = json!({"stage":id,"state":"unresolved","detail":v});
                record(&marker, &row)?;
                self.rows.push(row);
                Ok(None)
            }
            Err(e) => {
                let row = json!({"stage":id,"state":"local_stage_failed","fault":{"code":e.code,"message":e.message}});
                record(&marker, &row)?;
                self.rows.push(row);
                Ok(None)
            }
        }
    }
    fn draft(&mut self, id: &str, mut req: Value) -> Result<Option<(Value, PathBuf)>> {
        req["native_append_stage"] = json!(true);
        self.step_published(id, "component-draft.json", |out| {
            req["out"] = json!(out);
            crate::dxf_component_draft::run_draft_request_published(&raw(&req)?)
        })
    }
    fn stage_receipt_pin(&self, p: &Path) -> Result<String> {
        if let Some(value) = self
            .rows
            .iter()
            .rev()
            .find(|r| {
                r["state"] == "completed"
                    && r["receipt_path"]
                        .as_str()
                        .is_some_and(|s| Path::new(s) == p)
            })
            .and_then(|r| r["receipt_sha256"].as_str())
        {
            return Ok(value.to_owned());
        }
        pin(p)
    }
    fn append(
        &mut self,
        id: &str,
        draft: &(Value, PathBuf),
        prior: &mut Option<(Value, PathBuf)>,
    ) -> Result<bool> {
        self.append_bound(id, draft, prior, None)
    }
    fn append_bound(
        &mut self,
        id: &str,
        draft: &(Value, PathBuf),
        prior: &mut Option<(Value, PathBuf)>,
        explicit_checkpoint: Option<&Path>,
    ) -> Result<bool> {
        if draft.0["native_geometry_written"] != true {
            return Ok(false);
        }
        let cp = match explicit_checkpoint {
            Some(p) => p.to_path_buf(),
            None => draft
                .1
                .parent()
                .ok_or_else(|| bad("draft owner"))?
                .join("native/document/master.checkpoint.json"),
        };
        let cp_pin = s(&draft.0["native_checkpoint_sha256"])?;
        if pin(&cp)? != cp_pin {
            return Err(bad("native stage checkpoint changed"));
        }
        let native = self.native.clone();
        let native_sha = self.native_sha.clone();
        let mut req = json!({"schema":"tomoai.dxf-progressive-component-draft-request/1","native":native,"native_sha256":native_sha,
          "stages":[{"component_draft_path":draft.1,"component_draft_sha256":self.stage_receipt_pin(&draft.1)?,"checkpoint_path":cp,"checkpoint_sha256":cp_pin}]});
        if let Some((v, p)) = prior {
            req["prior"] = json!({"receipt_path":p,"receipt_sha256":self.stage_receipt_pin(p)?});
            if v["native_checkpoint_schema"] == "tomo.session-history/7" {
                req["checkpoint_schema"] = json!("compact");
            }
        }
        if let Some(next) = self.step_published(id, "progressive-component-draft.json", |out| {
            req["out"] = json!(out);
            crate::dxf_progressive_append::run_append_request_published(&raw(&req)?)
        })? {
            let path = path(&next.0["native_checkpoint_path"])?;
            if pin(&path)? != s(&next.0["native_checkpoint_sha256"])? {
                return Err(bad("accumulated checkpoint changed"));
            }
            *prior = Some(next);
            return Ok(true);
        }
        Ok(false)
    }
    fn append_series(
        &mut self,
        id: &str,
        drafts: &[(Value, PathBuf)],
        prior: &mut Option<(Value, PathBuf)>,
    ) -> Result<bool> {
        if drafts.is_empty() {
            return Ok(false);
        }
        let stages=drafts.iter().map(|d|{
            let cp=d.1.parent().ok_or_else(||bad("series draft owner"))?.join("native/document/master.checkpoint.json");
            let cp_pin=s(&d.0["native_checkpoint_sha256"])?;
            if d.0["native_geometry_written"]!=true || pin(&cp)?!=cp_pin{return Err(bad("series source checkpoint changed"));}
            Ok(json!({"component_draft_path":d.1,"component_draft_sha256":self.stage_receipt_pin(&d.1)?,"checkpoint_path":cp,"checkpoint_sha256":cp_pin}))
        }).collect::<Result<Vec<_>>>()?;
        let native = self.native.clone();
        let native_sha = self.native_sha.clone();
        let mut req = json!({"schema":"tomoai.dxf-progressive-component-draft-request/1","native":native,"native_sha256":native_sha,
            "checkpoint_schema":"compact","persist_append_series":true,"stages":stages});
        if let Some((_, p)) = prior {
            req["prior"] = json!({"receipt_path":p,"receipt_sha256":self.stage_receipt_pin(p)?});
        }
        if let Some(next) = self.step_published(id, "progressive-component-draft.json", |out| {
            req["out"] = json!(out);
            crate::dxf_progressive_append::run_append_request_published(&raw(&req)?)
        })? {
            let path = path(&next.0["native_checkpoint_path"])?;
            if pin(&path)? != s(&next.0["native_checkpoint_sha256"])? {
                return Err(bad("accumulated series checkpoint changed"));
            }
            *prior = Some(next);
            return Ok(true);
        }
        Ok(false)
    }
    fn finish(
        self,
        head: Option<(Value, PathBuf)>,
        ifc: Option<(Value, PathBuf)>,
    ) -> Result<Value> {
        let ifc_export_performed = ifc.is_some();
        let mut v = json!({"schema":"tomoai.dxf-reconstructed-case/1","state":if self.registration_selection.as_ref().is_some_and(|v|v["state"]=="awaiting_owner_selection"){"case_registration_selection_required"}else if self.paused{"case_paused_at_completed_stage"}else if ifc.is_some(){"source_bound_partial_ifc_ready"}else if head.is_some(){"source_bound_native_candidate_ready"}else{"source_evidence_only"},
          "stages":self.rows,"reused_stage_count":self.reused,"design_confirmation_notices":self.design_confirmation_notices,"source_resolution_mode":self.source_resolution_mode,"source_assumptions":self.source_assumptions,"native_head":head.map(|(v,p)|json!({"receipt_path":p,"receipt_sha256":pin(&p).ok(),"checkpoint_path":v["native_checkpoint_path"],"checkpoint_sha256":v["native_checkpoint_sha256"],"logical_component_count":v["logical_component_count"],"native_occurrence_count":v["actual_native_occurrence_count"]})),
          "ifc":ifc.map(|(v,p)|json!({"receipt_path":p,"receipt_sha256":pin(&p).ok(),"receipt":v})),
          "ifc_export_performed":ifc_export_performed,"provider_calls":0,"physical_registration_verified":false,"measurement_verified":false,"independent_evaluation_performed":false,"official_score":null,"complete_reconstruction_claim":false});
        if let Some(selection) = self.registration_selection {
            v["registration_selection"] = selection;
        }
        let summary = self.root.join(format!(
            "summary-{:04}-{}.json",
            self.rows.len(),
            s(&v["state"])?
        ));
        if !summary.exists() {
            record(&summary, &v)?;
        }
        Ok(v)
    }
}
pub fn run_reconstructed_case_request(bytes: &[u8]) -> Result<Value> {
    let _native_evidence_scope = crate::dxf_building_evidence::begin_case_report_scope();
    let _prepared_scope = crate::dxf_prepared_pages::begin_case_prepared_scope();
    let _inventory_scope = crate::dxf_sheet_registration::begin_case_inventory_scope();
    let req =
        crate::request::strict_json(bytes).map_err(|_| bad("reconstructed case request JSON"))?;
    if req["schema"] != "tomoai.dxf-reconstruct-case-request/1"
        || req["allow_isolated_draft"] != true
    {
        return Err(bad("explicit isolated reconstructed case required"));
    }
    let mode = crate::source_resolution_policy::SourceResolutionMode::from_request(&req)?;
    let root = path(&req["out"])?;
    let selection = req.get("registration_selection");
    if selection.is_some_and(|v| {
        !root.exists()
            || v.as_object().is_none_or(|o| {
                o.is_empty()
                    || o.keys()
                        .any(|k| k != "reference_scope_id" && k != "source_successor")
            })
    }) {
        return Err(bad("registration selection applies to a retained case with a scope or host source successor"));
    }
    let supplied_selection = selection
        .and_then(|v| v.get("reference_scope_id"))
        .map(|v| s(v).map(str::to_owned))
        .transpose()?;
    let supplied_successor = selection.and_then(|v| v.get("source_successor"));
    if supplied_successor.is_some_and(|v| {
        v.as_object().is_none_or(|o| {
            o.len() != 2 || !v["case_result"].is_string() || !v["case_result_sha256"].is_string()
        })
    }) {
        return Err(bad("host source successor requires result path and pin"));
    }
    let native = path(&req["native"])?;
    let sha = s(&req["native_sha256"])?.to_owned();
    if !root.is_absolute() || pin(&native)? != sha {
        return Err(bad("case output and pinned native required"));
    }
    let case = path(&req["case_root"])?;
    let tol = req["axis_match_tolerance_mm"]
        .as_f64()
        .ok_or_else(|| bad("axis match tolerance required"))?;
    if !tol.is_finite() || tol <= 0. {
        return Err(bad("positive axis match tolerance required"));
    }
    // Mirror the existing intake boundary: only root instruction and DXFs
    // in input/ (or the flat case directory), never evaluator material.
    let input_dir = if case.join("input").is_dir() {
        case.join("input")
    } else {
        case.clone()
    };
    let mut input_paths = vec![case.join("instruction.md")];
    for entry in fs::read_dir(input_dir).map_err(|_| bad("case input directory"))? {
        let entry = entry.map_err(|_| bad("case input entry"))?;
        if entry
            .file_type()
            .map_err(|_| bad("case input type"))?
            .is_file()
            && entry
                .path()
                .extension()
                .and_then(|v| v.to_str())
                .is_some_and(|v| v.eq_ignore_ascii_case("dxf"))
        {
            input_paths.push(entry.path());
        }
    }
    input_paths.sort();
    let inputs = input_paths
        .iter()
        .map(|p| Ok(json!({"path":p,"sha256":pin(p)?})))
        .collect::<Result<Vec<_>>>()?;
    let mut identity_request = req.clone();
    // Omitted mode and explicit strict_review are the same historical policy.
    // A different autonomous case identity must not rewrite an older run.
    if !mode.permits_autonomous_draft() {
        identity_request
            .as_object_mut()
            .ok_or_else(|| bad("case request object"))?
            .remove("source_resolution_mode");
    }
    identity_request
        .as_object_mut()
        .ok_or_else(|| bad("case request object"))?
        .remove("stop_after_stage");
    identity_request
        .as_object_mut()
        .unwrap()
        .remove("retry_failed_ifc");
    identity_request
        .as_object_mut()
        .unwrap()
        .remove("family_decision");
    identity_request
        .as_object_mut()
        .unwrap()
        .remove("retry_failed_family_receipt");
    identity_request
        .as_object_mut()
        .unwrap()
        .remove("retry_family_exchange_profile");
    identity_request
        .as_object_mut()
        .unwrap()
        .remove("registration_selection");
    let identity = json!({"request":identity_request,"input_pins":inputs});
    if root.exists() {
        if read(&root.join("request.json"))? != identity {
            return Err(bad("case continuation identity differs"));
        }
    } else {
        fs::create_dir(&root).map_err(|_| bad("fresh reconstructed case directory"))?;
        record(&root.join("request.json"), &identity)?;
    }
    let mut run = Run {
        root,
        rows: vec![],
        design_confirmation_notices: vec![],
        source_resolution_mode: mode,
        source_assumptions: vec![],
        registration_selection: None,
        reused: 0,
        stop_after: req["stop_after_stage"].as_str().map(str::to_owned),
        paused: false,
        native: native.clone(),
        native_sha: sha.clone(),
    };
    let mut sources =
        json!({"case_root":case,"native":native,"native_sha256":sha,"axis_match_tolerance_mm":tol});
    if mode.permits_autonomous_draft() {
        sources["source_resolution_mode"] = json!(mode);
    }
    for k in ["prepared_sources", "source_time_budget_seconds"] {
        if !req[k].is_null() {
            sources[k] = req[k].clone()
        }
    }
    let Some((mut src, mut src_path)) = run.step("sources", "result.json", |out| {
        sources["out"] = json!(out);
        crate::dxf_case_pipeline::run_case_sources(sources)
    })?
    else {
        return run.finish(None, None);
    };
    // Keep small source-stage diagnostics in the public result even when a
    // batch harness retires its temporary per-source evidence directory.
    // No geometry, source labels, or raw native report are copied here.
    if let Some(row) = run.rows.iter_mut().rev().find(|r| r["stage"] == "sources") {
        let reference = &src["reference_selection"];
        row["source_diagnostics"] = json!({"registration_state":src["registration_state"],"registration_fault":src["registration_fault"],"reference_selection":{"basis":reference["basis"],"eligible_nominal_candidate_count":reference["eligible_nominal_candidate_count"],"title_matching_candidate_count":reference["title_matching_candidate_count"],"owner_origin_candidate_count":reference["owner_origin_candidate_count"]},"sources":src["source_results"].as_array().into_iter().flatten().map(|r|json!({"source_id":r["source_id"],"state":r["state"],"fault":r["fault"],"source_record_count":r["source_record_count"],"native_curve_count":r["native_curve_count"],"sheet_grid_scope_count":r["sheet_grid_scopes"],"grid_evidence_summary":r["grid_evidence_summary"]})).collect::<Vec<_>>()});
    }
    if src["state"] != "full_case_sources_ready" {
        return run.finish(None, None);
    }
    if run.paused {
        return run.finish(None, None);
    }
    let registration_from_sources = src["registration_state"] == "nominal_candidates_ready";
    if registration_from_sources {
        if supplied_selection.is_some() || supplied_successor.is_some() {
            return Err(bad(
                "registration already accepted; no replacement selection",
            ));
        }
        // Source preparation can complete registration itself. This is the
        // same requested boundary as a separate registration stage.
        if run.stop_after.as_deref() == Some("registration") {
            run.paused = true;
            return run.finish(None, None);
        }
    }
    let st = src["inventory_pins"]
        .as_array()
        .and_then(|rows| rows.iter().find(|x| x["source_id"] == "structural"))
        .ok_or_else(|| bad("structure inventory"))?;
    let (table, table_sha_owned) = if src["structural_level_table"]["state"] == "source_table_read"
    {
        (
            path(&src["structural_level_table"]["receipt"])?,
            s(&src["structural_level_table"]["receipt_sha256"])?.to_owned(),
        )
    } else {
        let Some((_,p))=run.step("structural-levels","level-tables.json",|out|crate::dxf_level_tables::run_level_table_request(&raw(&json!({"schema":"tomoai.dxf-source-level-table-request/1","native":native,"native_sha256":sha,"out":out,"source":st}))?))?else{return run.finish(None,None)};
        let pin = pin(&p)?;
        (p, pin)
    };
    let table_sha = table_sha_owned.as_str();
    let (reg, reg_result) = if registration_from_sources {
        (src.clone(), src_path.clone())
    } else {
        let Some((reg,reg_result))=run.step("registration","result.json",|out|crate::dxf_case_pipeline::resume_case_registration(&raw(&json!({"case_result":src_path,"case_result_sha256":pin(&src_path)?,"native":native,"native_sha256":sha,"out":out,"axis_match_tolerance_mm":tol,"source_resolution_mode":mode}))?))? else{return run.finish(None,None)};
        if reg["state"] == "nominal_candidates_ready" {
            if supplied_selection.is_some() || supplied_successor.is_some() {
                return Err(bad(
                    "registration already accepted; no replacement selection",
                ));
            }
            (reg, reg_result)
        } else {
            if run.paused {
                return run.finish(None, None);
            }
            let binding_path = run.root.join("registration-source-successor.json");
            let binding = if binding_path.exists() {
                let v = read(&binding_path)?;
                if supplied_successor.is_some_and(|p| p != &v) {
                    return Err(bad("retained source successor differs"));
                }
                Some(v)
            } else {
                supplied_successor.cloned()
            };
            if let Some(binding) = &binding {
                if !binding_path.exists()
                    && run
                        .root
                        .join("registration-selection-decision.json")
                        .exists()
                {
                    return Err(bad("registration already selected"));
                }
                let active = path(&binding["case_result"])?;
                let next = crate::dxf_case_pipeline::verify_retained_source_successor(
                    &src_path,
                    &active,
                    s(&binding["case_result_sha256"])?,
                    &native,
                    &sha,
                )?;
                if !binding_path.exists() {
                    record(&binding_path, binding)?;
                }
                src = next;
                src_path = active;
            }
            let offer_stage = if binding.is_some() {
                "registration-selection-offer-successor"
            } else {
                "registration-selection-offer"
            };
            // Preserve the original unresolved registration receipt and marker.
            // The actual choice catalog is a distinct immutable local stage.
            // Keep the previous offer in the append-only summary as well.
            if binding.is_some() && run.root.join("registration-selection-offer.json").exists() {
                let _ = run.step("registration-selection-offer", "result.json", |_| {
                    Err(bad("retained original offer missing"))
                })?;
            }
            let Some((offer,_))=run.step(offer_stage,"result.json",|out|{
                let evidence=crate::dxf_case_pipeline::inspect_case_registration_selection_with_mode(&src_path,&pin(&src_path)?,&native,&sha,mode)?;
                let offer=json!({"schema":"tomoai.dxf-case-registration-selection-offer/1","state":"actual_retained_scope_candidates","previous_registration_sha256":pin(&reg_result)?,"active_case_source_sha256":pin(&src_path)?,"host_source_successor":binding,"reference_selection":evidence,"geometry_written":false,"provider_calls":0});
                fs::create_dir(out).map_err(|_|bad("registration selection offer output"))?;
                record(&out.join("result.json"),&offer)?;
                Ok(offer)
            })? else {return run.finish(None,None)};
            let evidence = &offer["reference_selection"];
            let compatible = evidence["owner_compatible_scope_ids"]
                .as_array()
                .ok_or_else(|| bad("actual registration candidate list"))?;
            let auto = evidence["selected_scope_id"].as_str();
            let decision_path = run.root.join("registration-selection-decision.json");
            let decision = if decision_path.exists() {
                let decision = read(&decision_path)?;
                if supplied_selection
                    .as_ref()
                    .is_some_and(|id| decision["reference_scope_id"] != *id)
                {
                    return Err(bad("retained registration selection differs"));
                }
                decision
            } else {
                let choice = supplied_selection.as_deref().or(auto);
                let Some(id) = choice else {
                    run.registration_selection = Some(
                        json!({"state":if evidence["owner_selection_required"]==true{"awaiting_owner_selection"}else{"no_owner_compatible_nominal_mapping"},"reference_selection":evidence,"project_write_authorized":false}),
                    );
                    return run.finish(None, None);
                };
                if !compatible.iter().any(|v| v == id) || auto.is_some_and(|actual| actual != id) {
                    return Err(bad(
                        "selection is not an actual owner-compatible nominal scope",
                    ));
                }
                let decision = json!({"reference_scope_id":id,"basis":if supplied_selection.is_some(){"explicit_owner_selection"}else{"unique_actual_nominal_scope"}});
                record(&decision_path, &decision)?;
                decision
            };
            let id = s(&decision["reference_scope_id"])?;
            let Some((next,next_path))=run.step("registration-selection","result.json",|out|{
                let mut request=json!({"case_result":src_path,"case_result_sha256":pin(&src_path)?,"native":native,"native_sha256":sha,"out":out,"axis_match_tolerance_mm":tol,"source_resolution_mode":mode});
                if decision["basis"]=="explicit_owner_selection"{request["reference_scope_id"]=json!(id);}
                crate::dxf_case_pipeline::resume_case_registration(&raw(&request)?)
            })? else {return run.finish(None,None)};
            run.registration_selection = Some(
                json!({"state":next["state"],"decision":decision,"reference_selection":next["reference_selection"],"project_write_authorized":false}),
            );
            if next["state"] != "nominal_candidates_ready" {
                return run.finish(None, None);
            }
            if next["reference_selection"]["selected_scope_id"] != id {
                return Err(bad(
                    "registration successor scope differs from the retained selection",
                ));
            }
            if run.paused || run.stop_after.as_deref() == Some("registration") {
                run.paused = true;
                return run.finish(None, None);
            }
            (next, next_path)
        }
    };
    // Active derived inventory follows the verified source successor, while
    // the original structural level receipt remains retained.
    let input = src_path
        .parent()
        .unwrap()
        .join("case-input/case-inputs.json");
    let inventories = src["inventory_pins"].clone();
    let rows = inventories
        .as_array()
        .ok_or_else(|| bad("inventory list"))?;
    let arch = rows
        .iter()
        .find(|x| x["source_id"] == "architectural")
        .ok_or_else(|| bad("architecture inventory"))?;
    let st = rows
        .iter()
        .find(|x| x["source_id"] == "structural")
        .ok_or_else(|| bad("structure inventory"))?;
    let registration = reg_result
        .parent()
        .unwrap()
        .join(s(&reg["registration_leaf"])?);
    let reg_sha = s(&reg["registration_sha256"])?;
    let mut head = None;
    let mut supports = Vec::<Value>::new();
    if let Some((_,p))=run.step("vertical-plan","result.json",|out|crate::dxf_case_pipeline::run_case_vertical_draft(&raw(&json!({"registration_result":reg_result,"registration_result_sha256":pin(&reg_result)?,"case_result":src_path,"case_result_sha256":pin(&src_path)?,"level_table":table,"level_table_sha256":table_sha,"native":native,"native_sha256":sha,"out":out,"allow_isolated_draft":true,"all_source_intervals":true,"plan_only":true}))?))?{
        let planned=p.parent().unwrap().join("draft-request.json");
        if planned.is_file(){if let Some(d)=run.draft("vertical-native",read(&planned)?)?{if run.append("vertical-append",&d,&mut head)?{supports.push(json!({"path":d.1,"sha256":pin(&d.1)?}))}}}
    }
    if let Some((_,p))=run.step("horizontal-plan","horizontal-plan.json",|out|crate::dxf_case_horizontal::run_horizontal_plan_request(&raw(&json!({"schema":"tomoai.dxf-case-horizontal-plan-request/1","source_resolution_mode":mode,"native":native,"native_sha256":sha,"registration":registration,"registration_sha256":reg_sha,"level_table":table,"level_table_sha256":table_sha,"inventories":inventories,"out":out,"case_inputs":input,"case_inputs_sha256":src["case_input_sha256"]}))?))?{
        let beam_plan=p.parent().unwrap().join("beam-request.json");
        let slab_plan=p.parent().unwrap().join("slab-request.json");
        let joint_retained=run.root.join("horizontal-joint-native.json").exists();
        let old_horizontal=run.root.join("beam-native.json").exists()||run.root.join("slab-native.json").exists();
        // Reuse an already committed joint stage or ordinary historical
        // horizontal chain. Do not silently replace prior accepted geometry.
        let actual_joint=joint_retained||(!old_horizontal&&beam_plan.is_file()&&slab_plan.is_file()&&crate::dxf_source_joint_material::applicable(&read(&slab_plan)?)?);
        if actual_joint{
            let prior=head.as_ref().map(|(_,p)|Ok::<_,Fault>(json!({"receipt_path":p,"receipt_sha256":pin(p)?}))).transpose()?;
            let beam=read(&beam_plan)?;let slab=read(&slab_plan)?;
            if let Some(joint)=run.step("horizontal-joint-native","progressive-component-draft.json",|out|crate::dxf_source_joint_material::run_joint(&beam,&slab,out,prior))?{
                if joint.0["actual_joint_beam_plate_verified"]==true&&joint.0["native_graph_verified"]==true{
                    let root=joint.1.parent().unwrap();
                    for leaf in ["plate/joint-admitted-component-draft.json","beam/component-draft.json"]{
                        let path=root.join(leaf);supports.push(json!({"path":path,"sha256":pin(&path)?}));
                    }
                    head=Some(joint);
                }
            }
        }else{
        for kind in ["beam","slab"]{
            let plan=p.parent().unwrap().join(format!("{kind}-request.json"));
            if plan.is_file(){let mut draft_req=read(&plan)?; if kind=="slab" {draft_req["scoped_registration"]["support_component_receipts"]=json!(supports);} if let Some(d)=run.draft(&format!("{kind}-native"),draft_req)?{if run.append(&format!("{kind}-append"),&d,&mut head)?{supports.push(json!({"path":d.1,"sha256":pin(&d.1)?}))}}}
        }
        }
        // Additional authored nonrectangular plates in ordinary autonomous
        // horizontal stages. Never insert new geometry into a historical
        // accepted datum/envelope chain; resume only an existing stage.
        if !actual_joint && mode.permits_autonomous_draft() && slab_plan.is_file()
            && (!run.root.join("datums.json").exists() || run.root.join("explicit-slab-native.json").exists()) {
            let mut slab=read(&slab_plan)?;
            slab["source_resolution_mode"]=json!(mode);
            if let Some(request)=crate::dxf_source_explicit_plates::ordinary_explicit_plate_request(&slab,&supports)?{
                if let Some(d)=run.step("explicit-slab-native","component-draft.json",|out|
                    crate::dxf_source_explicit_plates::run_ordinary_explicit_plate_stage(request,out))?{
                    if d.0["append_eligible"]==true && run.append("explicit-slab-append",&d,&mut head)?{
                        supports.push(json!({"path":d.1,"sha256":pin(&d.1)?}));
                    }
                }
            }
        }
    }
    if let Some((_,p))=run.step("datums","source-vertical-datums.json",|out|crate::dxf_source_vertical_datums::run_vertical_datum_request(&raw(&json!({"schema":"tomoai.dxf-source-vertical-datums-request/1","native":native,"native_sha256":sha,"architectural":arch,"structural":st,"structural_level_table":table,"structural_level_table_sha256":table_sha,"case_inputs":input,"case_inputs_sha256":src["case_input_sha256"],"registration":registration,"registration_sha256":reg_sha,"source_resolution_mode":mode,"out":out}))?))?{
        // A previously accepted envelope is immutable; do not insert a new
        // foundation into that historical append chain on ordinary resume.
        if !run.root.join("envelope-plan.json").exists() || run.root.join("foundation-native.json").exists() {
            use crate::dxf_source_explicit_plates::{foundation_stage_request,run_foundation_stage,PlateRole};
            let datums_sha=pin(&p)?;
            if let Some(mut request)=foundation_stage_request(st,&registration,reg_sha,&table,table_sha,&p,&datums_sha,&native,&sha,PlateRole::FoundationRaft)?{
                request["source_resolution_mode"]=json!(mode);
                if let Some(d)=run.step("foundation-native","component-draft.json",|out|run_foundation_stage(request,out,&supports))?{
                    if d.0["append_eligible"]==true && run.append("foundation-append",&d,&mut head)? {
                        supports.push(json!({"path":d.1,"sha256":pin(&d.1)?}));
                    }
                }
            }
            // Without its independent plan outline, the first floor ground
            // slab is a separate editable concept, not building material.
            if let Some(mut request)=foundation_stage_request(st,&registration,reg_sha,&table,table_sha,&p,&datums_sha,&native,&sha,PlateRole::GroundSlabSharedBoundaryConcept)?{
                request["source_resolution_mode"]=json!(mode);
                if mode.permits_autonomous_draft() {
                    if let Some(d)=run.step("ground-slab-native","component-draft.json",|out|run_foundation_stage(request,out,&supports))?{
                        if d.0["append_eligible"]==true && run.append("ground-slab-append",&d,&mut head)? {
                            supports.push(json!({"path":d.1,"sha256":pin(&d.1)?}));
                        }
                    }
                } else {
                    let _=run.step("ground-slab-concept","component-draft.json",|out|run_foundation_stage(request,out,&[]))?;
                }
            }
        }
        if let Some((env,ep))=run.step("envelope-plan","envelope-plan.json",|out|crate::dxf_case_envelope::run_envelope_plan_request(&raw(&json!({"schema":"tomoai.dxf-case-envelope-plan-request/1","native":native,"native_sha256":sha,"registration":registration,"registration_sha256":reg_sha,"source_datums":p,"source_datums_sha256":pin(&p)?,"structural_level_table":table,"structural_level_table_sha256":table_sha,"inventories":inventories,"out":out,"support_component_receipts":supports,"adjustable_window_sill_concept_mm":req["adjustable_window_sill_concept_mm"],"source_resolution_mode":mode}))?))?{
            let grouped=req["persist_append_series"]==true && mode.permits_autonomous_draft() && crate::reference_runner::native_checkpoint_context::supports_native_append_batch(&native, &sha)?;
            let mut pending=Vec::<(Value,PathBuf)>::new(); let mut group=0usize;
            let mut envelope_wall_top_witnesses=std::collections::BTreeMap::<u32,Vec<Value>>::new();
            for row in env["actual_source_level_selections"].as_array().into_iter().flatten(){
                if let Some(leaf)=row["request_leaf"].as_str(){
                    let planned=ep.parent().unwrap().join(leaf);
                    let id=leaf.strip_suffix("-request.json").ok_or_else(||bad("envelope stage identity"))?;
                    // Never insert a new supplement into an already accepted
                    // historical envelope chain; resume an existing supplement only.
                    let supplement_allowed = !run.root.join(format!("append-envelope-{id}.json")).exists()
                        || run.root.join(format!("envelope-jamb-walls-{id}.json")).exists();
                    let ordinary_floor=row["level_key"].as_str().and_then(|s|s.strip_prefix("floor_")).and_then(|v|v.parse::<u32>().ok());
                    let preceding=ordinary_floor.and_then(|n|n.checked_sub(1)).and_then(|n|envelope_wall_top_witnesses.get(&n)).cloned().unwrap_or_default();
                    let mut envelope_request=read(&planned)?;
                    let mut envelope_supports=supports.clone();
                    envelope_supports.extend(preceding);
                    envelope_request["scoped_registration"]["support_component_receipts"]=json!(envelope_supports);
                    if let Some(d)=run.draft(&format!("envelope-{id}"),envelope_request)?{
                        let accepted=if grouped {if d.0["native_geometry_written"]==true {pending.push(d.clone());true}else{false}}else{run.append(&format!("append-envelope-{id}"),&d,&mut head)?};
                        if accepted {
                            if let Some(n)=ordinary_floor {
                                envelope_wall_top_witnesses.insert(n,vec![json!({"path":d.1,"sha256":pin(&d.1)?})]);
                            }
                        }
                        if accepted && mode.permits_autonomous_draft() && supplement_allowed
                            && d.0["accepted_component_candidates"].as_array().into_iter().flatten().any(|c|
                                matches!(c["class"].as_str(),Some("door"|"window")) && c["actual_opening_footprint_basis"]=="actual_source_wall_jamb_pair")
                        {
                            let mut request=read(&planned)?;
                            let mut prior_supports=envelope_supports.clone();
                            prior_supports.push(json!({"path":d.1,"sha256":pin(&d.1)?}));
                            request["scoped_registration"]["support_component_receipts"]=json!(prior_supports);
                            request["scoped_registration"]["trim_new_walls_against_verified_rectangular_supports"]=json!(true);
                            request["scoped_registration"]["selections"][0]["allowed_classes"]=json!(["wall"]);
                            request["scoped_registration"]["selections"][0]["derive_source_opening_adjacent_wall_faces"]=json!(true);
                            if let Some(supplement)=run.draft(&format!("envelope-jamb-walls-{id}"),request)?{
                                let supplement_accepted=if grouped {if supplement.0["native_geometry_written"]==true {pending.push(supplement.clone());true}else{false}} else {run.append(&format!("append-envelope-jamb-walls-{id}"),&supplement,&mut head)?};
                                if supplement_accepted {
                                    if let Some(n)=ordinary_floor {
                                        envelope_wall_top_witnesses.entry(n).or_default().push(json!({"path":supplement.1,"sha256":pin(&supplement.1)?}));
                                    }
                                }
                            }
                        }
                    }
                    if let Some(leaf)=row["separate_adjustable_window_proposal_request_leaf"].as_str(){let _=run.draft(&format!("concept-{id}"),read(&ep.parent().unwrap().join(leaf))?)?;}
                    if grouped && pending.len()>=4 {group+=1;run.append_series(&format!("append-envelope-series-{group:03}"),&pending,&mut head)?;pending.clear();}
                }
            }
            if grouped && !pending.is_empty(){group+=1;run.append_series(&format!("append-envelope-series-{group:03}"),&pending,&mut head)?;}
        }
    }
    // Source-observed families are prepared after the structural/envelope and
    // wall-host head is final. Explicit legacy owner choices retain their
    // independent stage order and existing resume semantics.
    let mut automatic_family = None;
    if req["review_source_families"] != false {
        let family_datums = run.root.join("datums/source-vertical-datums.json");
        if let Some((catalog, p)) = run.step("family-review", "catalog.json", |out| {
            crate::dxf_case_families::review_with_datum_mode(
                out,
                &native,
                &sha,
                &inventories,
                &registration,
                reg_sha,
                &table,
                table_sha,
                Some(&family_datums),
                mode,
            )
        })? {
            if catalog["actual_mapped_candidate_count"]
                .as_u64()
                .unwrap_or(0)
                > 0
            {
                let decision_path = run.root.join("family-decision.json");
                let supplied = &req["family_decision"];
                let decision = if decision_path.exists() {
                    let decision = read(&decision_path)?;
                    if !supplied.is_null() && supplied != &decision {
                        return Err(bad("previous family decision differs"));
                    }
                    decision
                } else if run.paused {
                    return run.finish(head, None);
                } else if supplied.is_null() {
                    if let Some(decision) =
                        crate::dxf_case_families::observed_isolated_decision(&catalog, &pin(&p)?)
                    {
                        record(&decision_path, &decision)?;
                        decision
                    } else if req["review_source_families"] == true {
                        run.paused = true;
                        return run.finish(head, None);
                    } else {
                        json!({"skip":true,"reason":"no unique source-observed family controls"})
                    }
                } else {
                    if supplied["catalog_sha256"] != pin(&p)?
                        || (!supplied["skip"].as_bool().unwrap_or(false)
                            && supplied["isolated_draft_approved"] != true)
                    {
                        return Err(bad(
                            "actual catalog pin and explicit family approval required",
                        ));
                    }
                    record(&decision_path, supplied)?;
                    supplied.clone()
                };
                if decision["skip"] != true
                    && decision["source_bound_isolated_proposal"] == true
                    && req["retry_failed_family_receipt"] != true
                    && !run.root.join("family-native-receipt-retry.json").exists()
                {
                    automatic_family = Some((catalog, decision));
                } else if decision["skip"] != true {
                    let previous = run.root.join("family-native");
                    let failed = run.root.join("family-native.json").is_file()
                        && read(&run.root.join("family-native.json"))?["state"]
                            == "local_stage_failed";
                    let retry = failed
                        && (run.root.join("family-native-receipt-retry.json").exists()
                            || req["retry_failed_family_receipt"] == true);
                    let result = if retry {
                        let _ = run.step("family-native", "result.json", |_| {
                            Err(bad("never regenerate prior family"))
                        })?;
                        run.step("family-native-receipt-retry", "result.json", |out| {
                            crate::dxf_case_families::recover_receipt(out, &previous)
                        })?
                    } else {
                        run.step("family-native", "result.json", |out| {
                            crate::dxf_case_families::execute(
                                out, &catalog, &decision, &native, &sha,
                            )
                        })?
                    };
                    if let Some((result, _)) =
                        result.filter(|_| decision["source_bound_isolated_proposal"] != true)
                    {
                        if let Some(p) = result["component_draft_path"].as_str() {
                            let p = PathBuf::from(p);
                            if pin(&p)? != s(&result["component_draft_sha256"])? {
                                return Err(bad("family draft receipt changed"));
                            }
                            let d = (read(&p)?, p);
                            let cp = path(&result["checkpoint_path"])?;
                            if pin(&cp)? != s(&result["checkpoint_sha256"])? {
                                return Err(bad("family checkpoint changed"));
                            }
                            run.append_bound("family-append", &d, &mut head, Some(&cp))?;
                        }
                    }
                }
            }
        }
    }
    // Host corrections consume only the exact accumulated source-bound head.
    // A missing or unlinked source opening remains unresolved, not invented.
    if let Some((head_value, prior)) = head.clone() {
        let old = run.root.join("wall-hosts/component-draft.json");
        let old_head = if old.exists() {
            read(&old)?["prior_native_checkpoint_sha256"].clone()
        } else {
            Value::Null
        };
        let changed = old.exists() && old_head != head_value["native_checkpoint_sha256"];
        let suffix = if changed {
            format!("-{}", &s(&head_value["native_checkpoint_sha256"])?[..12])
        } else {
            String::new()
        };
        if let Some(d)=run.step(&format!("wall-hosts{suffix}"),"component-draft.json",|out|crate::dxf_source_wall_hosts::run_wall_request(&raw(&json!({"schema":"tomoai.dxf-source-wall-hosts-request/1","prior_receipt":prior,"prior_receipt_sha256":pin(&prior)?,"native":native,"native_sha256":sha,"out":out}))?))?{
            run.append(&format!("wall-hosts-append{suffix}"),&d,&mut head)?;
        }
    }
    if let Some((catalog, decision)) = automatic_family {
        assemble_observed_families(&mut run, &mut head, &catalog, &decision)?;
    }
    let mut profile_retry = false;
    if let Some((_, prior)) = head.clone() {
        if run.root.join("family-profile-rebind.json").exists()
            || req["retry_family_exchange_profile"] == true
        {
            let root = run.root.clone();
            if let Some(next) = run.step(
                "family-profile-rebind",
                "progressive-component-draft.json",
                |out| crate::dxf_case_families::rebind_planar_exchange(out, &root, &prior),
            )? {
                head = Some(next);
                profile_retry = true;
            }
        }
    }
    let mut exported = None;
    if let Some((v, p)) = head.as_ref() {
        let export_native = if req["export_native"].is_null() {
            native.clone()
        } else {
            path(&req["export_native"])?
        };
        let export_sha = if req["export_native"].is_null() {
            sha.as_str()
        } else {
            s(&req["export_native_sha256"])?
        };
        if pin(&export_native)? != export_sha {
            return Err(bad("IFC native carrier pin differs"));
        }
        let cp = path(&v["native_checkpoint_path"])?;
        if pin(&cp)? != s(&v["native_checkpoint_sha256"])? {
            return Err(bad("final native checkpoint changed"));
        }
        // A known terminal local IFC failure can be retried explicitly using
        // the unchanged native head. Keep the failed receipt and old directory.
        let failed_marker = run.root.join("ifc.json");
        let failed =
            failed_marker.exists() && read(&failed_marker)?["state"] == "local_stage_failed";
        let retry =
            failed && (run.root.join("ifc-retry.json").exists() || req["retry_failed_ifc"] == true);
        let ifc_stage = if retry {
            let _ = run.step("ifc", "result.json", |_| {
                Err(bad("never replay old known failure"))
            })?;
            "ifc-retry"
        } else {
            "ifc"
        };
        let old_result = run.root.join(ifc_stage).join("result.json");
        let changed = old_result.exists()
            && read(&old_result)?["source_checkpoint_sha256"] != v["native_checkpoint_sha256"];
        let stage = if profile_retry {
            format!("ifc-profile-retry-{}", &pin(p)?[..12])
        } else if changed {
            format!(
                "{ifc_stage}-successor-{}",
                &s(&v["native_checkpoint_sha256"])?[..12]
            )
        } else {
            ifc_stage.to_owned()
        };
        exported = run.step(&stage, "result.json", |out| {
            let value = crate::cad2bim_ifc_progressive_mapping::export_cad2bim_ifc_progressive(
                p,
                &cp,
                &export_native,
                export_sha,
                out,
            )?;
            Ok(value.result)
        })?;
        if let Some((v, p)) = exported.as_ref() {
            if v["actual_ifc_exported"] != true
                || v["source_checkpoint_sha256"]
                    != head.as_ref().unwrap().0["native_checkpoint_sha256"]
                || pin(&p.parent().unwrap().join("model.ifc"))? != s(&v["ifc_sha256"])?
            {
                return Err(bad("IFC artifact changed"));
            }
        }
    }
    run.finish(head, exported)
}

/// Normal owning-case post-host transition. The prior is a verified native
/// head, not a model-provided geometry recipe. Reuse committed steps on resume.
fn assemble_observed_families(
    run: &mut Run,
    head: &mut Option<(Value, PathBuf)>,
    catalog: &Value,
    decision: &Value,
) -> Result<()> {
    let mode = run.source_resolution_mode;
    let native = run.native.clone();
    let sha = run.native_sha.clone();
    if let Some((_, prior)) = head.clone() {
        let prior_sha = pin(&prior)?;
        let old_proposal = run.root.join("family-native");
        let family_id = format!("family-native-resolved-{}", &prior_sha[..12]);
        let old_marker = run.root.join("family-native.json");
        if let Some((proposal,p))=run.step(&family_id,"result.json",|out|{
                if old_proposal.join("result.json").is_file(){
                    let marker=read(&old_marker)?;
                    let old_result=old_proposal.join("result.json");
                    if marker["state"]!="completed" || pin(&old_result)?!=s(&marker["receipt_sha256"])? {return Err(bad("previous family proposal receipt not committed"));}
                    let previous=read(&old_result)?;
                    if previous["source_evidence_sha256"]!=catalog["source_evidence_sha256"] {return Err(bad("retained family proposal belongs to another source review"));}
                    let prepared=old_proposal.join("execute-host/prepared-000001");
                    fs::create_dir(out).map_err(|_|bad("fresh resolved family directory"))?;
                    let draft=out.join("draft");
                    let host=crate::dxf_source_family_execute::SourceFamilyStageHost{native:&native,native_sha256:&sha,out:&draft,isolated_draft_approved:true};
                    let v=match crate::dxf_source_family_execute::execute_resolved_source_family_stage(&prepared,s(&previous["source_recipe_sha256"])?,s(&previous["source_binding_sha256"])?,s(&previous["source_evidence_sha256"])?,&prior,&prior_sha,&host){
                        Ok(v)=>v,
                        Err(e) if !draft.exists()=>json!({"state":"retained_source_family_proposal_unresolved","previous_proposal":old_proposal.join("result.json"),"previous_proposal_sha256":pin(&old_proposal.join("result.json"))?,"terminal_resolution_unresolved":{"code":e.code,"message":e.message},"native_geometry_written":false,"append_eligible":false}),
                        Err(e)=>return Err(e),
                    };
                    record(&out.join("result.json"),&v)?;Ok(v)
                } else if old_proposal.exists(){
                    // An interrupted old stage is not evidence of a completed
                    // native operation and is not silently replayed.
                    Ok(json!({"state":"previous_source_family_proposal_incomplete","append_eligible":false}))
                } else {
                    crate::dxf_case_families::execute_with_prior(out,&catalog,&decision,&native,&sha,Some((&prior,&prior_sha)))
                }
            })? {
                if proposal["state"]=="isolated_native_source_family_terminal_resolution_verified" && proposal["prior_progressive_receipt_sha256"]==prior_sha {
                    let resolved=p.parent().ok_or_else(||bad("source family receipt owner"))?.join("draft");
                    let actual=read(&resolved.join("result.json"))?;
                    if ["component_draft_sha256","component_draft_path","checkpoint_path","checkpoint_sha256","prior_progressive_receipt_sha256"].iter().any(|k|actual[*k]!=proposal[*k]) {return Err(bad("resolved source family proposal receipt differs"));}
                    let append_id=format!("family-design-append-{}",&prior_sha[..12]);
                    if let Some((admitted,_))=run.step(&append_id,"result.json",|out|{
                        fs::create_dir(out).map_err(|_|bad("fresh source family design stage"))?;
                        let next=out.join("append");
                        let result=crate::dxf_source_family_execute::append_resolved_source_family_stage_with_mode(&prior,&prior_sha,&resolved,&crate::dxf_source_family_execute::SourceFamilyStageHost{native:&native,native_sha256:&sha,out:&next,isolated_draft_approved:true},mode)?;
                        let receipt=next.join("progressive-component-draft.json");
                        let audit=out.join("actual-family-material-contact-proof.json");
                        let v=json!({"state":"source_family_design_draft_appended","prior_receipt_sha256":prior_sha,"progressive_receipt_path":receipt,"progressive_receipt_sha256":pin(&receipt)?,"actual_material_contact_proof_path":audit,"actual_material_contact_proof_sha256":pin(&audit)?,"native_checkpoint_path":result["native_checkpoint_path"],"native_checkpoint_sha256":result["native_checkpoint_sha256"],"logical_component_count":result["logical_component_count"],"native_occurrence_count":result["actual_native_occurrence_count"],"apply_performed":false,"provider_calls":0,"native_geometry_written":true});
                        record(&out.join("result.json"),&v)?;Ok(v)
                    })? {
                        let rp=path(&admitted["progressive_receipt_path"])?;
                        let ap=path(&admitted["actual_material_contact_proof_path"])?;
                        let cp=path(&admitted["native_checkpoint_path"])?;
                        if admitted["prior_receipt_sha256"]!=prior_sha || pin(&rp)?!=s(&admitted["progressive_receipt_sha256"])? || pin(&ap)?!=s(&admitted["actual_material_contact_proof_sha256"])? || pin(&cp)?!=s(&admitted["native_checkpoint_sha256"])? {return Err(bad("source family design admission proof changed"));}
                        let audit=read(&ap)?;
                                                let clearance_ok=audit["actual_positive_material_overlap_count"]==0 ||
                            (mode.permits_autonomous_draft()&&audit["unresolved_positive_material_overlap_count"]==0
                            && audit["source_resolution_mode"]==json!(mode)
                            && audit["approved_structural_junctions"].as_array().is_some_and(|v|Some(v.len() as u64)==audit["actual_positive_material_overlap_count"].as_u64()));
                        if audit["prior_receipt_sha256"]!=prior_sha || !clearance_ok || audit["family_checkpoint_sha256"]!=proposal["checkpoint_sha256"] {return Err(bad("source family design clearance proof changed"));}
                        run.collect_design_notices(&append_id,&json!({"schema":"tomoai.dxf-component-draft/1","design_confirmation_notices":audit["design_confirmation_notices"]}));
                        *head=Some((read(&rp)?,rp));
                    }
                }
            }
    } else {
        let _ = run.step("family-native", "result.json", |out| {
            crate::dxf_case_families::execute(out, &catalog, &decision, &native, &sha)
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod registration_selection_tests {
    use super::*;

    // Actual self-authored two-sheet DXFs and a pinned native carrier; opt-in
    // because the default library test does not provision external binaries.
    #[test]
    #[ignore = "requires local generic DXF pair and native carrier"]
    fn actual_retained_registration_selection() {
        let fixture = PathBuf::from(std::env::var_os("TOMOAI_CASE_RESUME_FIXTURE").unwrap());
        let root = PathBuf::from(std::env::var_os("TOMOAI_CASE_RESUME_OUT").unwrap());
        let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
        fs::create_dir(&root).unwrap();
        let owner = root.join("owner");
        let case = owner.join("case");
        fs::create_dir_all(case.join("input")).unwrap();
        fs::copy(
            fixture.join("user-selected-a.dxf"),
            case.join("input/architecture.dxf"),
        )
        .unwrap();
        fs::copy(
            fixture.join("user-selected-b.dxf"),
            case.join("input/structure.dxf"),
        )
        .unwrap();
        let instruction="Drawing units: mm. Positive X from axis 1 to axis 3, spacing 7 m. Positive Y from axis A to axis C, spacing 10 m.";
        fs::write(case.join("instruction.md"), instruction).unwrap();
        let out = owner.join("pipeline");
        let req = json!({"schema":"tomoai.dxf-reconstruct-case-request/1","case_root":case,
            "out":out,"native":native,"native_sha256":pin(&native).unwrap(),"axis_match_tolerance_mm":1.0,
            "source_time_budget_seconds":120,"allow_isolated_draft":true});
        let first = run_reconstructed_case_request(&raw(&req).unwrap()).unwrap();
        assert_eq!(
            first["state"], "case_registration_selection_required",
            "{first}"
        );
        let old = read(&out.join("sources/result.json")).unwrap();
        let mut prepared = serde_json::Map::new();
        for row in old["source_results"].as_array().unwrap() {
            prepared.insert(
                row["source_sha256"].as_str().unwrap().to_owned(),
                row["prepared_pages"].clone(),
            );
        }
        let updated = owner.join("updated-derived-source");
        crate::dxf_case_pipeline::run_case_sources(json!({"case_root":case,"native":native,"native_sha256":req["native_sha256"],"axis_match_tolerance_mm":1,"out":updated,"prepared_sources":prepared})).unwrap();
        let old_markers = [
            "sources.json",
            "registration.json",
            "registration-selection-offer.json",
        ]
        .map(|name| (out.join(name), pin(&out.join(name)).unwrap()));
        let evidence = &first["registration_selection"]["reference_selection"];
        let actual = evidence["owner_compatible_scope_candidates"]
            .as_array()
            .unwrap();
        assert_eq!(actual.len(), 2);
        let id = actual
            .iter()
            .find(|row| {
                row["title_candidates"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|t| t["raw_text"] == "FIRST FLOOR PLAN")
            })
            .unwrap()["reference_scope_id"]
            .clone();
        let level_path = out.join("structural-levels/level-tables.json");
        let old_level = if level_path.is_file() {
            Some((level_path.clone(), pin(&level_path).unwrap()))
        } else {
            old["structural_level_table"]["receipt"].as_str().map(|p| {
                (
                    PathBuf::from(p),
                    old["structural_level_table"]["receipt_sha256"]
                        .as_str()
                        .unwrap()
                        .to_owned(),
                )
            })
        };
        let new_result = updated.join("result.json");
        use crate::dxf_case_mcp::{DxfCaseBinding, DxfCaseSession, DxfCaseSource};
        let source = |leaf| {
            let path = case.join("input").join(leaf);
            DxfCaseSource {
                sha256: pin(&path).unwrap(),
                path,
            }
        };
        let mut session = DxfCaseSession::open(DxfCaseBinding {
            architecture: source("architecture.dxf"),
            structure: source("structure.dxf"),
            instruction: instruction.to_owned(),
            shared_units: None,
            native: native.clone(),
            native_sha256: pin(&native).unwrap(),
            export_native: None,
            out: owner,
            axis_match_tolerance_mm: 1.0,
            source_time_budget_seconds: 120,
            adjustable_window_sill_concept_mm: None,
            allow_isolated_draft: true,
            allow_local_preview: false,
        })
        .unwrap();
        // An untrusted model cannot send the ambiguous selector, and the
        // trusted host still needs the explicit confirmation value.
        assert!(session
            .query(&json!({"operation":"continue","scope_id":id}))
            .is_err());
        assert!(session
            .resume_registration_from_owner(id.as_str(), false, None)
            .is_err());
        let source_pin = pin(&new_result).unwrap();
        let mut result = session
            .resume_registration_from_owner(id.as_str(), true, Some((new_result, source_pin)))
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(90);
        while result["state"] == "running" {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(50));
            result = session.host_status();
        }
        let second = &result["case_summary"];
        assert_eq!(
            result["registration_catalog"]["review"]["active_source"],
            "verified_derived_source_successor"
        );
        assert_eq!(result["append_eligible"], false);
        assert_eq!(result["project_write_authorized"], false);
        assert_eq!(
            second["state"], "case_paused_at_completed_stage",
            "{second}"
        );
        assert_eq!(
            second["registration_selection"]["state"],
            "nominal_candidates_ready"
        );
        assert_eq!(
            second["registration_selection"]["reference_selection"]["selected_scope_id"],
            id
        );
        for (p, sha) in old_markers {
            assert_eq!(pin(&p).unwrap(), sha);
        }
        assert!(out
            .join("registration-selection-offer-successor.json")
            .exists());
        if let Some((p, sha)) = old_level {
            assert_eq!(pin(&p).unwrap(), sha);
        }
        let actual_selected = read(&out.join("registration-selection/result.json")).unwrap();
        assert!(
            actual_selected["unique_nominal_mapping_count"]
                .as_u64()
                .unwrap()
                > 0
        );
        assert!(out.join("registration-selection/result.json").exists());
    }
}

#[cfg(test)]
mod source_family_case_tests {
    use super::*;
    #[test]
    #[ignore = "actual retained source catalog and pinned native prior; no provider or source reparse"]
    fn actual_post_host_source_family_case_and_resume() {
        let ep = |k| PathBuf::from(std::env::var_os(k).unwrap());
        let root = ep("TOMOAI_ACTUAL_AUTO_FAMILY_CASE_OUT");
        let prior = ep("TOMOAI_ACTUAL_FAMILY_PRIOR_RECEIPT");
        let catalog_path = ep("TOMOAI_ACTUAL_AUTO_FAMILY_CATALOG");
        let native = ep("TOMOAI_NATIVE_CLI");
        let native_sha = std::env::var("TOMOAI_NATIVE_SHA256").unwrap();
        let prior_sha = pin(&prior).unwrap();
        assert_eq!(
            prior_sha,
            std::env::var("TOMOAI_ACTUAL_FAMILY_PRIOR_SHA").unwrap()
        );
        let cat_sha = pin(&catalog_path).unwrap();
        assert_eq!(
            cat_sha,
            std::env::var("TOMOAI_ACTUAL_AUTO_FAMILY_CATALOG_SHA").unwrap()
        );
        let catalog = read(&catalog_path).unwrap();
        let decision =
            crate::dxf_case_families::observed_isolated_decision(&catalog, &cat_sha).unwrap();
        fs::create_dir(&root).unwrap();
        let make_run = || Run {
            root: root.clone(),
            rows: Vec::new(),
            design_confirmation_notices: Vec::new(),
            source_resolution_mode:
                crate::source_resolution_policy::SourceResolutionMode::StrictReview,
            source_assumptions: Vec::new(),
            registration_selection: None,
            reused: 0,
            stop_after: None,
            paused: false,
            native: native.clone(),
            native_sha: native_sha.clone(),
        };
        let mut run = make_run();
        let mut head = Some((read(&prior).unwrap(), prior.clone()));
        assemble_observed_families(&mut run, &mut head, &catalog, &decision).unwrap();
        let (actual, receipt) = head.unwrap();
        assert!(
            actual["logical_component_count"].as_u64().unwrap()
                > read(&prior).unwrap()["logical_component_count"]
                    .as_u64()
                    .unwrap()
        );
        assert!(run
            .rows
            .iter()
            .any(|r| r["receipt_state"] == "source_family_design_draft_appended"));
        assert!(!run.design_confirmation_notices.is_empty());
        let exact = pin(&receipt).unwrap();
        let mut resumed = make_run();
        let mut head = Some((read(&prior).unwrap(), prior.clone()));
        assemble_observed_families(&mut resumed, &mut head, &catalog, &decision).unwrap();
        assert_eq!(resumed.reused, 2);
        assert_eq!(pin(&head.unwrap().1).unwrap(), exact);
        assert_eq!(pin(&prior).unwrap(), prior_sha);
    }
}

#[cfg(test)]
mod in_process_stage_receipt_tests {
    use super::*;

    #[test]
    fn replaying_a_pause_at_a_committed_stage_does_not_run_the_next_stage() {
        let root = std::env::temp_dir().join(format!(
            "tomoai-case-pause-replay-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let make_run = |stop_after| Run {
            root: root.clone(),
            rows: vec![],
            design_confirmation_notices: vec![],
            source_resolution_mode:
                crate::source_resolution_policy::SourceResolutionMode::StrictReview,
            source_assumptions: vec![],
            registration_selection: None,
            reused: 0,
            stop_after,
            paused: false,
            native: PathBuf::new(),
            native_sha: String::new(),
        };
        let complete = |dir: &Path| {
            let value = json!({"state":"source_ready","native_geometry_written":false});
            fs::create_dir(dir).unwrap();
            fs::write(dir.join("result.json"), raw(&value)?).unwrap();
            Ok(value)
        };
        let mut initial = make_run(Some("sources".into()));
        let (_, source_path) = initial
            .step("sources", "result.json", complete)
            .unwrap()
            .unwrap();
        assert!(initial.paused);
        let source_bytes = fs::read(source_path).unwrap();
        let mut replay = make_run(Some("sources".into()));
        let (_, retained_source) = replay
            .step("sources", "result.json", |_| {
                panic!("do not repeat source work")
            })
            .unwrap()
            .unwrap();
        let skipped = replay
            .step("registration", "result.json", complete)
            .unwrap();
        let leaked_stage = root.join("registration.json").exists();
        let summary = replay.finish(None, None).unwrap();
        assert_eq!(fs::read(retained_source).unwrap(), source_bytes);
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(summary["state"], "case_paused_at_completed_stage");
        assert_eq!(summary["reused_stage_count"], 1);
        assert!(skipped.is_none());
        assert!(!leaked_stage, "a pause replay launched a new stage");
    }

    #[test]
    fn producer_receipt_pin_is_recorded_and_resume_rechecks_actual_bytes() {
        let root = std::env::temp_dir().join(format!(
            "tomoai-stage-publish-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let make_run = || Run {
            root: root.clone(),
            rows: vec![],
            design_confirmation_notices: vec![],
            source_resolution_mode:
                crate::source_resolution_policy::SourceResolutionMode::StrictReview,
            source_assumptions: vec![],
            registration_selection: None,
            reused: 0,
            stop_after: None,
            paused: false,
            native: PathBuf::new(),
            native_sha: String::new(),
        };
        let mut run = make_run();
        let value = json!({"state":"source_bound_candidate","native_geometry_written":false});
        let exact = crate::agent_loop::hash(&raw(&value).unwrap());
        let (actual, path) = run
            .step_published("draft", "result.json", |dir| {
                fs::create_dir(dir).unwrap();
                let bytes = raw(&value)?;
                fs::write(dir.join("result.json"), &bytes).unwrap();
                Ok((value.clone(), crate::agent_loop::hash(&bytes)))
            })
            .unwrap()
            .unwrap();
        assert_eq!(actual, value);
        assert_eq!(run.stage_receipt_pin(&path).unwrap(), exact);
        assert_eq!(pin(&path).unwrap(), exact);
        let mut resumed = make_run();
        let (resumed_value, _) = resumed
            .step_published("draft", "result.json", |_| {
                panic!("do not republish a committed stage")
            })
            .unwrap()
            .unwrap();
        assert_eq!(resumed_value, value);
        assert_eq!(resumed.reused, 1);
        fs::write(&path, b"changed").unwrap();
        assert!(make_run()
            .step_published("draft", "result.json", |_| panic!(
                "do not republish a changed stage"
            ))
            .is_err());
        fs::remove_file(path).unwrap();
        fs::remove_file(root.join("draft.json")).unwrap();
        fs::remove_dir(root.join("draft")).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
