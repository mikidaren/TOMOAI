use super::professional_dwg_cli;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};
use tomoai_core::types::{ErrorCode, Fault, Result};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    ledger_root: PathBuf,
    cases: Vec<Case>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    action: String,
    request: Value,
}
fn bad(message: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, message)
}
fn fingerprint(v: &Value) -> Result<String> {
    let b = serde_json::to_vec(v).map_err(|_| bad("batch manifest encoding"))?;
    Ok(Sha256::digest(b)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}
fn create_record(path: &Path, v: &Value) -> Result<()> {
    let raw = serde_json::to_vec(v).map_err(|_| bad("batch record encoding"))?;
    let mut opts = OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts
        .open(path)
        .map_err(|_| bad("batch record already exists or unavailable"))?;
    file.write_all(&raw)
        .and_then(|_| file.sync_all())
        .map_err(|_| bad("batch record write outcome unknown"))
}
fn read_record(path: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}
fn unknown(id: &str, reason: &str) -> Value {
    json!({"case_id":id,"state":"unknown_no_replay","reason":reason,"reused":false,"automatic_replay_authorized":false})
}
pub fn help() -> Value {
    json!({"schema":"tomoai.headless-professional-dwg-batch-help/1",
        "usage":"tomoai agent-professional-dwg batch < batch.json",
        "request":{"ledger_root":"ABS new or existing exact batch ledger","cases":[{"id":"case-1","action":"start|inspect|continue|prepare-dxf|export-ifc|map-export-ifc|reconstruct-dxf|prepare-case|prepare-case-sources","request":"same explicit single-case request object; prepare-dxf uses dxf-reference-collection-request/1; export-ifc uses explicit-native-ifc-export-request/1; map-export-ifc uses cad2bim-map-export-ifc-request/1; reconstruct-dxf uses dxf-to-ifc-request/1; prepare-case discovers case_root input files and owner instruction"}]},
        "description":"Independent explicit cases, sequential execution, per-case budget and terminal/error status. Repeat identical manifest only reuses finished records; a started case without a valid terminal result is not replayed. Other cases continue. prepare-dxf is local read-only multi-source collection/nominal alignment only, not DXF modeling. export-ifc uses an actual native checkpoint and owner-supplied mapping, not semantic inference. map-export-ifc derives a standard mapping from an accepted source-bound native component draft, then exports it. reconstruct-dxf runs source collection, semantic inventory, isolated native draft, automatic mapping and native IFC export with explicit owner assumptions. No automatic model fallback, project write or evaluation score."})
}
pub fn run(value: Value) -> Result<Value> {
    let manifest_sha = fingerprint(&value)?;
    let batch: Batch =
        serde_json::from_value(value).map_err(|_| bad("invalid Professional DWG batch request"))?;
    if !batch.ledger_root.is_absolute() || batch.cases.is_empty() {
        return Err(bad(
            "absolute batch ledger and at least one explicit case required",
        ));
    }
    let mut ids = BTreeSet::new();
    let mut outputs = BTreeSet::new();
    for case in &batch.cases {
        if case.id.is_empty()
            || case.id.len() > 64
            || !case
                .id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
            || !ids.insert(case.id.as_str())
            || !matches!(
                case.action.as_str(),
                "start"
                    | "inspect"
                    | "continue"
                    | "prepare-dxf"
                    | "export-ifc"
                    | "map-export-ifc"
                    | "reconstruct-dxf"
                    | "prepare-case"
                    | "prepare-case-sources"
            )
        {
            return Err(bad(
                "unique batch case ID and explicit single-case action required",
            ));
        }
        if case.action != "inspect" {
            let output_field = if matches!(
                case.action.as_str(),
                "prepare-dxf"
                    | "export-ifc"
                    | "map-export-ifc"
                    | "reconstruct-dxf"
                    | "prepare-case"
                    | "prepare-case-sources"
            ) {
                "out"
            } else {
                "output_root"
            };
            let path = case.request[output_field]
                .as_str()
                .map(PathBuf::from)
                .ok_or_else(|| bad("each batch build case needs independent output_root"))?;
            if !path.is_absolute() || !outputs.insert(path) {
                return Err(bad("distinct absolute batch build output roots required"));
            }
        }
    }
    let manifest = batch.ledger_root.join("manifest.json");
    if !batch.ledger_root.exists() {
        fs::create_dir(&batch.ledger_root)
            .map_err(|_| bad("batch ledger directory unavailable"))?;
        create_record(
            &manifest,
            &json!({"schema":"tomoai.professional-dwg-batch-ledger/1","manifest_sha256":manifest_sha,"case_count":batch.cases.len()}),
        )?;
    }
    if read_record(&manifest)
        .as_ref()
        .is_none_or(|v| v["manifest_sha256"] != manifest_sha)
    {
        return Err(bad(
            "batch ledger manifest changed or missing; no automatic replay",
        ));
    }
    let mut rows = Vec::new();
    for case in batch.cases {
        let started = batch.ledger_root.join(format!("{}.started.json", case.id));
        let finished = batch.ledger_root.join(format!("{}.finished.json", case.id));
        let case_sha =
            fingerprint(&json!({"id":case.id,"action":case.action,"request":case.request}))?;
        if finished.exists() {
            let Some(mut old) = read_record(&finished) else {
                rows.push(unknown(&case.id, "terminal_record_unreadable"));
                continue;
            };
            if old["case_sha256"] != case_sha || old["case_id"] != case.id {
                rows.push(unknown(&case.id, "terminal_record_pin_mismatch"));
                continue;
            }
            old["reused"] = json!(true);
            rows.push(old);
            continue;
        }
        if create_record(
            &started,
            &json!({"case_id":case.id,"case_sha256":case_sha,"automatic_replay_authorized":false}),
        )
        .is_err()
        {
            rows.push(unknown(&case.id, "started_or_unavailable_without_terminal"));
            continue;
        }
        let elapsed = std::time::Instant::now();
        let result = if case.action == "prepare-case-sources" {
            tomoai_core::dxf_case_pipeline::run_case_sources(case.request)
        } else if case.action == "prepare-case" {
            tomoai_core::dxf_case_input::run_case_request(case.request)
        } else if case.action == "prepare-dxf" {
            serde_json::to_vec(&case.request)
                .map_err(|_| bad("DXF collection request encoding"))
                .and_then(|raw| tomoai_core::dxf_reference_collection::run_collection_request(&raw))
                .map(|mut status| {
                    let all_read = status["sources"].as_array().is_some_and(|rows| {
                        rows.iter().all(|s| s["state"] == "native_source_page_read")
                    });
                    status["state"] = json!(if all_read {
                        "source_collection_prepared"
                    } else {
                        "source_collection_partial"
                    });
                    status["source_stage_only"] = json!(true);
                    status["native_model_generated"] = json!(false);
                    status
                })
        } else if case.action == "reconstruct-dxf" {
            serde_json::to_vec(&case.request)
                .map_err(|_| bad("DXF to IFC request encoding"))
                .and_then(|raw| tomoai_core::explicit_ifc_export::run_dxf_to_ifc_request(&raw))
        } else if case.action == "map-export-ifc" {
            serde_json::to_vec(&case.request)
                .map_err(|_| bad("mapped IFC export request encoding"))
                .and_then(|raw| tomoai_core::explicit_ifc_export::run_map_export_request(&raw))
        } else if case.action == "export-ifc" {
            serde_json::to_vec(&case.request)
                .map_err(|_| bad("IFC export request encoding"))
                .and_then(|raw| tomoai_core::explicit_ifc_export::run_export_request(&raw))
        } else {
            professional_dwg_cli::run(&case.action, case.request)
        };
        let mut row = match result {
            Ok(status) => {
                json!({"case_id":case.id,"case_sha256":case_sha,"action":case.action,"state":"returned","product_state":status["state"],"product_status":status})
            }
            Err(fault) => {
                json!({"case_id":case.id,"case_sha256":case_sha,"action":case.action,"state":"error","error":{"code":fault.code,"message":fault.message}})
            }
        };
        row["elapsed_ms"] = json!(elapsed.elapsed().as_millis());
        row["reused"] = json!(false);
        row["automatic_replay_authorized"] = json!(false);
        if create_record(&finished, &row).is_ok() {
            rows.push(row);
        } else {
            rows.push(unknown(&case.id, "terminal_record_outcome_unknown"));
        }
    }
    let exports = rows
        .iter()
        .filter(|r| r["product_status"]["ifc_export_performed"] == true)
        .count();
    let new_exports = rows
        .iter()
        .filter(|r| r["product_status"]["ifc_export_performed"] == true && r["reused"] == false)
        .count();
    Ok(
        json!({"schema":"tomoai.professional-dwg-batch-result/1","manifest_sha256":manifest_sha,"cases":rows,
        "automatic_replay_authorized":false,"ifc_export_performed":exports>0,
        "available_ifc_export_count":exports,"new_ifc_export_count":new_exports,"independent_evaluation_performed":false}),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Discovery {
    case_directory: PathBuf,
    out: PathBuf,
    #[serde(default)]
    source_pipeline: Option<Value>,
}
/// Discover each immediate case directory and use the ordinary batch ledger.
pub fn prepare_cases(value: Value) -> Result<Value> {
    let req: Discovery =
        serde_json::from_value(value).map_err(|_| bad("case discovery request fields"))?;
    if !req.case_directory.is_absolute() || !req.out.is_absolute() || !req.case_directory.is_dir() {
        return Err(bad("absolute case-directory parent and output required"));
    }
    if req.source_pipeline.as_ref().is_some_and(|v| !v.is_object()) {
        return Err(bad(
            "source_pipeline must be a shared case configuration object",
        ));
    }
    let mut dirs = Vec::new();
    for entry in fs::read_dir(&req.case_directory).map_err(|_| bad("case directory unreadable"))? {
        let entry = entry.map_err(|_| bad("case entry unreadable"))?;
        let path = entry.path();
        if entry
            .file_type()
            .map_err(|_| bad("case entry type unreadable"))?
            .is_dir()
            && (path.join("input").is_dir() || path.join("instruction.md").is_file())
        {
            dirs.push(path);
        }
    }
    dirs.sort();
    if dirs.is_empty() {
        return Err(bad(
            "no immediate case directories with input or instruction.md",
        ));
    }
    if !req.out.exists() {
        fs::create_dir(&req.out).map_err(|_| bad("case preparation output unavailable"))?;
    }
    let cases:Vec<_>=dirs.iter().enumerate().map(|(i,path)|{
        let id=format!("case-{:03}",i+1);
        let mut request=req.source_pipeline.clone().unwrap_or_else(||json!({}));
        request["case_root"]=json!(path);
        request["out"]=json!(req.out.join(&id));
        json!({"id":id,"action":if req.source_pipeline.is_some(){"prepare-case-sources"}else{"prepare-case"},"request":request})
    }).collect();
    run(json!({"ledger_root":req.out.join("ledger"),"cases":cases}))
}
