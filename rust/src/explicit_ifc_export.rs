/*! Local orchestration of explicit native IFC export. The TOMO3D carrier
owns all geometry, occurrence mapping validation and IFC writing. */
use crate::{
    reference_runner::digest_file,
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    native: PathBuf,
    native_sha256: String,
    checkpoint: PathBuf,
    checkpoint_sha256: String,
    mapping: PathBuf,
    mapping_sha256: String,
    out: PathBuf,
    time_budget_seconds: Option<u64>,
}
fn bad(message: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, message)
}
fn record(path: &Path, value: &Value) -> Result<()> {
    let bytes = serde_json::to_vec(value).map_err(|_| bad("IFC export result encoding"))?;
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .and_then(|mut f| f.write_all(&bytes).and_then(|_| f.sync_all()))
        .map_err(|_| bad("IFC export result publication unknown"))
}
fn check(req: &Request) -> Result<()> {
    for (path, sha, cap) in [
        (&req.native, &req.native_sha256, 256 * 1024 * 1024),
        (&req.checkpoint, &req.checkpoint_sha256, u64::MAX),
        (&req.mapping, &req.mapping_sha256, u64::MAX),
    ] {
        if !path.is_absolute() || digest_file(path, cap)? != *sha {
            return Err(Fault::new(
                ErrorCode::Stale,
                "native, checkpoint or explicit IFC mapping pin differs",
            ));
        }
    }
    Ok(())
}
/// The local owner supplies an actual native model and its explicit mapping.
/// Neither source recognition nor independent exchange verification is done here.
pub fn run_export_request(raw: &[u8]) -> Result<Value> {
    let value =
        crate::request::strict_json(raw).map_err(|_| bad("invalid IFC export request JSON"))?;
    let req: Request =
        serde_json::from_value(value).map_err(|_| bad("invalid IFC export request fields"))?;
    if req.schema != "tomoai.explicit-native-ifc-export-request/1"
        || !req.out.is_absolute()
        || req.out.exists()
        || req.time_budget_seconds == Some(0)
    {
        return Err(bad(
            "fresh isolated IFC export output and explicit mapping required",
        ));
    }
    check(&req)?;
    fs::create_dir(&req.out).map_err(|_| bad("fresh IFC export output unavailable"))?;
    let ifc = req.out.join("model.ifc");
    let stdout_path = req.out.join("native-receipt.json");
    let stderr_path = req.out.join("native-stderr.txt");
    let create = |path: &Path| -> Result<File> {
        OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(path)
            .map_err(|_| bad("fresh native IFC export receipt unavailable"))
    };
    let started = Instant::now();
    let mut child = Command::new(&req.native)
        .arg("ifc")
        .arg("export-model")
        .arg(&req.checkpoint)
        .arg("--mapping")
        .arg(&req.mapping)
        .arg("--out")
        .arg(&ifc)
        .current_dir(&req.out)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::from(create(&stdout_path)?))
        .stderr(Stdio::from(create(&stderr_path)?))
        .spawn()
        .map_err(|_| bad("pinned IFC exporter could not start"))?;
    let mut timed_out = false;
    let exit = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None)
                if req
                    .time_budget_seconds
                    .is_none_or(|secs| started.elapsed() < Duration::from_secs(secs)) =>
            {
                thread::sleep(Duration::from_millis(25))
            }
            Ok(None) => {
                timed_out = true;
                let _ = child.kill();
                break child.wait().ok();
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let unchanged = check(&req).is_ok();
    let raw_receipt: Option<Value> = File::open(&stdout_path)
        .ok()
        .and_then(|f| serde_json::from_reader(f).ok());
    let stdout_sha = digest_file(&stdout_path, u64::MAX).ok();
    let receipt = raw_receipt.as_ref();
    let bytes = fs::metadata(&ifc)
        .ok()
        .filter(|m| m.is_file() && m.len() > 0)
        .map(|m| m.len());
    let native_success = !timed_out
        && exit.is_some_and(|s| s.success())
        && unchanged
        && receipt.is_some_and(|r| {
            r["ok"] == true
                && r["command"] == "ifc export-model"
                && r["complete_scene_export"] == true
                && r["scope"] == "explicit_complete_native_occurrences"
                && r["occurrences"].is_array()
                && r["source_occurrences"].is_array()
                && bytes.is_some()
                && r["bytes"].as_u64() == bytes
        });
    let artifact_sha = if native_success {
        digest_file(&ifc, u64::MAX).ok()
    } else {
        None
    };
    let success = native_success && artifact_sha.is_some() && stdout_sha.is_some();
    let result = json!({
        "schema":"tomoai.explicit-native-ifc-export/1",
        "state":if success {"native_ifc_exported"} else if timed_out {"native_export_time_budget_exhausted"} else {"native_export_unverified"},
        "native_sha256":req.native_sha256,"checkpoint_sha256":req.checkpoint_sha256,"mapping_sha256":req.mapping_sha256,
        "explicit_mapping_only":true,"source_geometry_written":if unchanged{Some(false)}else{None},"inputs_unchanged":unchanged,
        "native_receipt_leaf":"native-receipt.json","native_receipt_sha256":stdout_sha,
        "native_stderr_leaf":"native-stderr.txt","native_exit_code":exit.and_then(|s|s.code()),"elapsed_ms":started.elapsed().as_millis(),
        "ifc_export_performed":success,"ifc_leaf":if success {Some("model.ifc")}else{None},
        "ifc_sha256":artifact_sha,"ifc_bytes":if success {bytes}else{None},
        "source_occurrence_count":receipt.and_then(|r|r["source_occurrences"].as_array()).map(Vec::len),
        "native_occurrence_count":receipt.and_then(|r|r["occurrences"].as_array()).map(Vec::len),
        "opening_count":receipt.map(|r|&r["opening_count"]),"filling_count":receipt.map(|r|&r["filling_count"]),
        "complete_scene_export":success,"provider_calls":0,"independent_evaluation_performed":false,"automatic_replay_authorized":false
    });
    record(&req.out.join("export-result.json"), &result)?;
    Ok(result)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MapExportRequest {
    schema: String,
    native: PathBuf,
    native_sha256: String,
    checkpoint: PathBuf,
    checkpoint_sha256: String,
    component_draft: PathBuf,
    component_draft_sha256: String,
    out: PathBuf,
    time_budget_seconds: Option<u64>,
}

/// Generate the native writer manifest solely from an accepted source-bound draft.
pub fn run_map_export_request(raw: &[u8]) -> Result<Value> {
    let value = crate::request::strict_json(raw)
        .map_err(|_| bad("invalid mapped IFC export request JSON"))?;
    let req: MapExportRequest = serde_json::from_value(value)
        .map_err(|_| bad("invalid mapped IFC export request fields"))?;
    if req.schema != "tomoai.cad2bim-map-export-ifc-request/1"
        || !req.out.is_absolute()
        || req.out.exists()
        || req.time_budget_seconds == Some(0)
    {
        return Err(bad("fresh isolated mapped IFC export output required"));
    }
    for (path, sha, cap) in [
        (&req.native, &req.native_sha256, 256 * 1024 * 1024),
        (&req.checkpoint, &req.checkpoint_sha256, u64::MAX),
        (&req.component_draft, &req.component_draft_sha256, u64::MAX),
    ] {
        if !path.is_absolute() || digest_file(path, cap)? != *sha {
            return Err(Fault::new(
                ErrorCode::Stale,
                "native, checkpoint or accepted component draft pin differs",
            ));
        }
    }
    fs::create_dir(&req.out).map_err(|_| bad("fresh mapping output unavailable"))?;
    let mapping = match crate::cad2bim_ifc_mapping::prepare_cad2bim_ifc_mapping(
        &req.component_draft,
        &req.checkpoint,
    ) {
        Ok(mapping) => mapping,
        Err(fault) => {
            let result = json!({"schema":"tomoai.cad2bim-map-export-ifc/1",
                "state":"mapping_unavailable","mapping_state":"unavailable",
                "export_state":"not_started","ifc_export_performed":false,
                "component_draft_sha256":req.component_draft_sha256,"checkpoint_sha256":req.checkpoint_sha256,
                "mapping_fault":{"code":fault.code,"message":fault.message},
                "provider_calls":0,"independent_evaluation_performed":false});
            record(&req.out.join("result.json"), &result)?;
            return Ok(result);
        }
    };
    if mapping.source_binding["component_draft_sha256"] != req.component_draft_sha256
        || mapping.source_binding["native_checkpoint_sha256"] != req.checkpoint_sha256
    {
        return Err(Fault::new(
            ErrorCode::Stale,
            "mapping source binding differs from pinned request",
        ));
    }
    let manifest_path = req.out.join("mapping.json");
    let binding_path = req.out.join("source-binding.json");
    record(&manifest_path, &mapping.manifest)?;
    record(&binding_path, &mapping.source_binding)?;
    let manifest_sha = digest_file(&manifest_path, u64::MAX)?;
    let binding_sha = digest_file(&binding_path, u64::MAX)?;
    let request = json!({"schema":"tomoai.explicit-native-ifc-export-request/1",
        "native":req.native,"native_sha256":req.native_sha256,
        "checkpoint":req.checkpoint,"checkpoint_sha256":req.checkpoint_sha256,
        "mapping":manifest_path,"mapping_sha256":manifest_sha,
        "out":req.out.join("export"),"time_budget_seconds":req.time_budget_seconds});
    let raw =
        serde_json::to_vec(&request).map_err(|_| bad("mapped native export request encoding"))?;
    let export = match run_export_request(&raw) {
        Ok(status) => status,
        Err(fault) => json!({"state":"native_export_unverified","ifc_export_performed":false,
            "fault":{"code":fault.code,"message":fault.message}}),
    };
    let draft_unchanged = digest_file(&req.component_draft, u64::MAX).ok().as_ref()
        == Some(&req.component_draft_sha256);
    let success = draft_unchanged && export["ifc_export_performed"] == true;
    let result = json!({"schema":"tomoai.cad2bim-map-export-ifc/1",
        "state":if success {"native_ifc_exported"} else {"mapped_export_unverified"},
        "mapping_state":"source_bound_mapping_prepared","mapping_leaf":"mapping.json","mapping_sha256":manifest_sha,
        "source_binding_leaf":"source-binding.json","source_binding_sha256":binding_sha,
        "component_draft_sha256":req.component_draft_sha256,"checkpoint_sha256":req.checkpoint_sha256,
        "component_draft_unchanged":draft_unchanged,"export_state":export["state"],"export":export,
        "ifc_export_performed":success,"ifc_leaf":if success {Some("export/model.ifc")}else{None},
        "provider_calls":0,"independent_evaluation_performed":false});
    record(&req.out.join("result.json"), &result)?;
    Ok(result)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DxfToIfcRequest {
    schema: String,
    out: PathBuf,
    draft_request: Value,
    ifc_native: PathBuf,
    ifc_native_sha256: String,
    ifc_time_budget_seconds: Option<u64>,
}

/// Orchestrates the already existing source recognition/draft and IFC stages.
/// Vertical/level rules are explicit owner assumptions, not generated targets.
pub fn run_dxf_to_ifc_request(raw: &[u8]) -> Result<Value> {
    let value =
        crate::request::strict_json(raw).map_err(|_| bad("invalid DXF to IFC request JSON"))?;
    let req: DxfToIfcRequest =
        serde_json::from_value(value).map_err(|_| bad("invalid DXF to IFC request fields"))?;
    if req.schema != "tomoai.dxf-to-ifc-request/1"
        || !req.out.is_absolute()
        || req.out.exists()
        || req.ifc_time_budget_seconds == Some(0)
        || !req.ifc_native.is_absolute()
        || digest_file(&req.ifc_native, 256 * 1024 * 1024)? != req.ifc_native_sha256
    {
        return Err(bad(
            "fresh isolated DXF to IFC output and pinned IFC carrier required",
        ));
    }
    let mut draft = req.draft_request;
    if draft["schema"] != "tomoai.dxf-component-draft-request/1"
        || !draft.is_object()
        || draft.get("out").is_some()
    {
        return Err(bad(
            "explicit DXF component draft request without independent output path required",
        ));
    }
    fs::create_dir(&req.out).map_err(|_| bad("fresh DXF to IFC output unavailable"))?;
    let draft_out = req.out.join("draft");
    draft["out"] = json!(draft_out);
    let draft_raw = serde_json::to_vec(&draft).map_err(|_| bad("DXF draft encoding"))?;
    let draft_result = match crate::dxf_component_draft::run_draft_request(&draft_raw) {
        Ok(result) => result,
        Err(fault) => {
            let result = json!({"schema":"tomoai.dxf-to-ifc/1","state":"source_or_draft_unavailable",
                "draft_state":"unavailable","mapping_state":"not_started","export_state":"not_started",
                "ifc_export_performed":false,"fault":{"code":fault.code,"message":fault.message},
                "provider_calls":0,"independent_evaluation_performed":false});
            record(&req.out.join("result.json"), &result)?;
            return Ok(result);
        }
    };
    let draft_path = draft_out.join("component-draft.json");
    let draft_pin = digest_file(&draft_path, u64::MAX)?;
    let native_generated = draft_result["native_geometry_written"] == true;
    let mut result = json!({"schema":"tomoai.dxf-to-ifc/1",
        "state":if native_generated {"native_draft_ready"}else{"native_draft_unavailable"},
        "draft_state":if native_generated {"native_draft_ready"}else{"native_draft_unavailable"},
        "draft_receipt_leaf":"draft/component-draft.json","draft_receipt_sha256":draft_pin,
        "source_collection_sha256":draft_result["source_collection_sha256"],
        "source_inventories":draft_result["source_inventories"],
        "accepted_component_count":draft_result["accepted_component_candidates"].as_array().map(Vec::len),
        "unresolved_candidate_count":draft_result["unresolved_component_candidates"].as_array().map(Vec::len),
        "measurement_verified":draft_result["measurement_verified"],
        "physical_registration_verified":draft_result["physical_registration_verified"],
        "native_checkpoint_sha256":draft_result["native_checkpoint_sha256"],
        "native_geometry_written":native_generated,
        "mapping_state":"not_started","export_state":"not_started","ifc_export_performed":false,
        "provider_calls":0,"independent_evaluation_performed":false});
    if native_generated {
        let checkpoint = draft_out.join("native/document/master.checkpoint.json");
        let mapped = json!({"schema":"tomoai.cad2bim-map-export-ifc-request/1","out":req.out.join("mapped-export"),
          "native":req.ifc_native,"native_sha256":req.ifc_native_sha256,
          "checkpoint":checkpoint,"checkpoint_sha256":draft_result["native_checkpoint_sha256"],
          "component_draft":draft_path,"component_draft_sha256":draft_pin,
          "time_budget_seconds":req.ifc_time_budget_seconds});
        let raw = serde_json::to_vec(&mapped).map_err(|_| bad("DXF mapped export encoding"))?;
        let mapped_result = match run_map_export_request(&raw) {
            Ok(status) => status,
            Err(fault) => json!({"state":"mapped_export_unverified","mapping_state":"unavailable",
                "export_state":"not_started","ifc_export_performed":false,"fault":{"code":fault.code,"message":fault.message}}),
        };
        result["state"] = mapped_result["state"].clone();
        result["mapping_state"] = mapped_result["mapping_state"].clone();
        result["export_state"] = mapped_result["export_state"].clone();
        result["ifc_export_performed"] = mapped_result["ifc_export_performed"].clone();
        if result["ifc_export_performed"] == true {
            result["ifc_leaf"] = json!("mapped-export/export/model.ifc");
        }
        result["mapped_export"] = mapped_result;
    }
    record(&req.out.join("result.json"), &result)?;
    Ok(result)
}
