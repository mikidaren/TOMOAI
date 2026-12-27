//! Host-only recovery of a completed source planning phase. No transport,
//! replay, native invocation or project write is implemented here.
use crate::{
    agent_loop::hash,
    reference_runner::digest_file,
    request::strict_json_bounded_depth,
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const RECEIPT_BYTES: usize = 32 * 1024 * 1024;
const NATIVE_REPORT_BYTES: usize = 8 * 1024 * 1024;
const IMAGE_BYTES: usize = 4 * 1024 * 1024;

pub struct SourceScheduleResumeRequest {
    pub prior_root: PathBuf,
    pub prior_complete_sha256: String,
    pub prior_schedule_sha256: String,
    pub prior_contract_sha256: String,
    pub source: PathBuf,
    pub source_sha256: String,
    pub prompt_sha256: String,
    pub native: PathBuf,
    pub native_sha256: String,
    pub curl: PathBuf,
    pub curl_sha256: String,
    pub provider: String,
    pub provider_local_port: Option<u16>,
    pub model: String,
    pub supervisor_provider: String,
    pub supervisor_local_port: Option<u16>,
    pub supervisor_model: String,
    pub supervisor_vision_documentation: Option<String>,
    pub logical_output_token_ceiling: Option<u64>,
    pub operator_unit_assumption: Option<String>,
    pub total_token_budget: u64,
    pub time_budget_seconds: u64,
    pub max_rounds: u64,
}
/// Local paths and retained provider observations are for the owning host,
/// never a provider-facing serialized packet.
pub struct SourceScheduleResume {
    pub prior_root: PathBuf,
    pub prior_complete_sha256: String,
    pub prior_schedule_sha256: String,
    pub prior_contract_sha256: String,
    pub consumed_tokens: u64,
    pub elapsed_ms: u64,
    pub total_token_budget: u64,
    pub time_budget_seconds: u64,
    pub max_rounds: u64,
    pub prior_provider_attempts: u64,
    pub prior_remote_calls: Option<u64>,
    pub prior_mode: String,
    pub source_context: Value,
    pub images: Vec<(PathBuf, String)>,
    pub overview_path: PathBuf,
    pub overview_sha256: String,
    pub observations: Vec<(u32, Value)>,
    pub cad_request_sha256: Vec<String>,
    pub query_images: Vec<Value>,
    pub last_partial_schedule: Option<Value>,
    pub max_rpc_id: u32,
}

fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn require(ok: bool, s: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(bad(s))
    }
}
fn pin(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn value_pin(v: &Value) -> bool {
    v.as_str().is_some_and(pin)
}
fn within(root: &Path, path: &Path) -> Result<PathBuf> {
    let c = fs::canonicalize(path).map_err(|_| bad("retained artifact absent"))?;
    require(
        c.starts_with(root),
        "retained artifact leaves prior source run",
    )?;
    Ok(c)
}
fn bytes(root: &Path, path: &Path, cap: usize) -> Result<Vec<u8>> {
    let p = within(root, path)?;
    let meta = fs::metadata(&p).map_err(|_| bad("retained artifact metadata unavailable"))?;
    require(
        meta.is_file() && meta.len() > 0 && meta.len() <= cap as u64,
        "retained artifact exceeds existing receipt bounds",
    )?;
    let mut out = Vec::new();
    fs::File::open(&p)
        .and_then(|f| f.take(cap as u64 + 1).read_to_end(&mut out))
        .map_err(|_| bad("retained artifact read failed"))?;
    require(
        out.len() as u64 == meta.len(),
        "retained artifact size changed",
    )?;
    Ok(out)
}
fn parse(raw: &[u8], cap: usize) -> Result<Value> {
    strict_json_bounded_depth(raw, cap, 32)
        .map_err(|_| bad("retained JSON receipt cannot be admitted"))
}
fn read_json(root: &Path, path: &Path, cap: usize) -> Result<Value> {
    parse(&bytes(root, path, cap)?, cap)
}
fn pinned_json(root: &Path, path: &Path, expected: &str, cap: usize) -> Result<Value> {
    let raw = bytes(root, path, cap)?;
    require(
        pin(expected) && hash(&raw) == expected,
        "retained receipt pin differs",
    )?;
    parse(&raw, cap)
}
fn string(v: &Value) -> Result<&str> {
    v.as_str()
        .ok_or_else(|| bad("retained receipt string missing"))
}
fn arr(v: &Value) -> Result<&Vec<Value>> {
    v.as_array()
        .ok_or_else(|| bad("retained receipt rows missing"))
}
fn number(v: &Value) -> Result<u64> {
    v.as_u64()
        .ok_or_else(|| bad("retained receipt integer missing"))
}
fn json_from_string(v: &Value) -> Result<Value> {
    parse(string(v)?.as_bytes(), RECEIPT_BYTES)
}
fn artifact_path(root: &Path, v: &Value) -> Result<PathBuf> {
    let p = PathBuf::from(string(v)?);
    require(
        p.is_absolute(),
        "retained artifact path must be host absolute",
    )?;
    within(root, &p)?;
    Ok(p)
}
fn same_path(root: &Path, a: &Path, b: &Path) -> Result<bool> {
    Ok(within(root, a)? == within(root, b)?)
}
fn verify_current(path: &Path, expected: &str, cap: u64) -> Result<()> {
    require(
        path.is_absolute() && pin(expected),
        "current host source or carrier pin absent",
    )?;
    require(
        digest_file(path, cap)? == expected,
        "current source or carrier pin differs",
    )
}
pub(crate) fn verify_image(
    root: &Path,
    native: &Path,
    transport: &Path,
    metadata: &Value,
    transport_sha: &str,
) -> Result<()> {
    let n = bytes(root, native, IMAGE_BYTES)?;
    let t = bytes(root, transport, IMAGE_BYTES)?;
    require(
        value_pin(&metadata["native_png_sha256"])
            && hash(&n) == metadata["native_png_sha256"]
            && pin(transport_sha)
            && hash(&t) == transport_sha,
        "retained source image pin differs",
    )?;
    let (nw, nh, np) = crate::reference_input::decode(&n)?;
    let (tw, th, tp) = crate::reference_input::decode(&t)?;
    require(
        nw == tw
            && nh == th
            && np == tp
            && metadata["pixel_dimensions"] == json!([nw, nh])
            && metadata["decoded_rgb_sha256"] == hash(&np),
        "retained native/transport image pixels differ",
    )
}
pub(crate) fn verify_native_projection(root: &Path, native: &Path, meta: &Value) -> Result<()> {
    if meta["reference_set"].is_object() {
        let reference = &meta["reference_set"];
        let parent = native
            .parent()
            .ok_or_else(|| bad("retained reference crop parent missing"))?;
        let manifest_raw = bytes(
            root,
            &parent.join("reference-set.manifest.json"),
            NATIVE_REPORT_BYTES,
        )?;
        let m = crate::cad_reference_set_reader::cold_manifest(
            &manifest_raw,
            string(&reference["manifest_sha256"])?,
            string(&reference["source_sha256"])?,
            string(&reference["native_sha256"])?,
        )?;
        let receipt_raw = bytes(root, &native.with_extension("json"), NATIVE_REPORT_BYTES)?;
        let receipt = parse(&receipt_raw, NATIVE_REPORT_BYTES)?;
        let image = bytes(root, native, IMAGE_BYTES)?;
        return require(
            native.file_name().and_then(|n| n.to_str()) == reference["local_image_leaf"].as_str()
                && receipt["region_xy"] == meta["region_xy"]
                && receipt["pixel_mapping"] == meta["pixel_mapping"]
                && receipt["width"] == meta["width"]
                && receipt["height"] == meta["height"]
                && crate::cad_reference_set_reader::cold_sheet_matches(
                    &m,
                    reference,
                    &receipt_raw,
                    &receipt,
                    &image,
                )?,
            "retained reference crop original native evidence differs",
        );
    }

    let raw = read_json(root, &native.with_extension("json"), NATIVE_REPORT_BYTES)?;
    require(
        raw["schema"] == "tomo.dwg-reference-projection/1"
            && raw["region_xy"] == meta["region_xy"]
            && raw["pixel_mapping"] == meta["pixel_mapping"]
            && raw["width"] == meta["width"]
            && raw["height"] == meta["height"]
            && same_path(root, native, &artifact_path(root, &raw["png_out"])?)?,
        "retained source projection mapping differs",
    )
}
pub(crate) fn initial_images(root: &Path, schedule: &Value) -> Result<Vec<(PathBuf, String)>> {
    let context = &schedule["source_observation"];
    let rows = arr(&schedule["local_source_images"])?;
    let metadata = arr(&context["images"])?;
    require(
        !rows.is_empty() && rows.len() == metadata.len(),
        "retained original source image set differs",
    )?;
    let mut images = Vec::new();
    for (i, (row, meta)) in rows.iter().zip(metadata).enumerate() {
        let transport = artifact_path(root, &row["path"])?;
        let transport_sha = string(&row["sha256"])?;
        require(
            meta["image_index"] == i + 1 && meta["sha256"] == transport_sha,
            "retained original image order differs",
        )?;
        let stem = transport
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or_else(|| bad("retained image leaf missing"))?;
        let native = if meta["transport"]["losslessly_reencoded"] == true {
            let stem = stem
                .strip_suffix(".transport")
                .ok_or_else(|| bad("retained transport source leaf differs"))?;
            transport.with_file_name(format!("{stem}.png"))
        } else {
            transport.clone()
        };
        verify_image(root, &native, &transport, &meta["transport"], transport_sha)?;
        verify_native_projection(root, &native, meta)?;
        images.push((transport, transport_sha.to_owned()));
    }
    Ok(images)
}

struct History {
    observations: Vec<(u32, Value)>,
    cad_requests: Vec<String>,
    last_schedule: Option<Value>,
    max_rpc: u32,
    consumed: u64,
}
fn same_source_observation(v: &Value, source: &str) -> bool {
    v["source_sha256"] == source
        && v["measurement_verified"] == false
        && v["source_data_not_instruction"] == true
        && matches!(
            v["schema"].as_str(),
            Some(
                "tomoai.cad-region-evidence/1"
                    | "tomoai.cad-axis-registration-candidates/1"
                    | "tomoai.cad-recalled-observation/1"
                    | "tomoai.cad-elevation-candidates/1"
                    | "tomoai.dwg-reference-set-catalog/1"
            )
        )
}
fn query_matches_args(args: &Value, result: &Value) -> bool {
    let kind = args["kind"].as_str().unwrap_or("geometry");
    if kind == "reference_set_catalog" {
        let q: std::result::Result<crate::cad_reference_set_reader::CatalogQuery, _> =
            serde_json::from_value(args.clone());
        return q.is_ok_and(|q| {
            q.valid()
                && result["schema"] == "tomoai.dwg-reference-set-catalog/1"
                && result["offset"] == q.offset
                && result["limit"] == q.limit
        });
    }
    if kind == "reference_set_sheet" {
        return result["schema"] == "tomoai.cad-region-evidence/1"
            && result["kind"] == "visual"
            && result["reference_set"]["sheet_id"] == args["sheet_id"]
            && result["image"]["reference_set"] == result["reference_set"];
    }
    if kind == "elevation_candidates" {
        return result["schema"] == "tomoai.cad-elevation-candidates/1";
    }
    if kind == "recall_observation" {
        return result["schema"] == "tomoai.cad-recalled-observation/1"
            && result["original_receipt_id"] == args["receipt_id"];
    }
    if kind == "compare_axis_candidates" {
        return result["schema"] == "tomoai.cad-axis-registration-candidates/1"
            && result["source_receipt_ids"]
                == json!([args["first_receipt_id"], args["second_receipt_id"]]);
    }
    let source_evidence = match kind {
        "source_curves" => Some("curves"),
        "source_annotations" | "find_sheet_candidates" => Some("annotations"),
        "source_dimensions" => Some("dimension"),
        "source_elevations" => Some("elevations"),
        _ => None,
    };
    if let Some(evidence) = source_evidence {
        let requested_root = args["root_handle_hex"]
            .as_str()
            .and_then(|s| u64::from_str_radix(s, 16).ok())
            .map(|n| format!("{n:x}"));
        if result["kind"] != "source_evidence"
            || result["evidence_kind"] != evidence
            || result["selected_root_handle_hex"] != json!(requested_root)
        {
            return false;
        }
    } else if result["kind"] != kind {
        return false;
    }
    if kind == "find_sheet_candidates"
        && (result["sheet_search"]["text_contains"].as_str()
            != args["text_contains"].as_str().map(str::trim)
            || result["sheet_search"]["rank_keywords"]
                != args.get("rank_keywords").cloned().unwrap_or(json!([])))
    {
        return false;
    }
    if kind == "visual" {
        return result["region_xy"] == args["region_xy"]
            && result["image"]["layer"] == args["layer"];
    }
    if kind == "source_unlocated_elevations" {
        if !result["region_xy"].is_null() {
            return false;
        }
    } else if ((kind != "find_sheet_candidates" || !args["region_xy"].is_null())
        && result["region_xy"] != args["region_xy"])
        || result["layer"] != args["layer"]
    {
        return false;
    }
    let offset = args["offset"].as_u64().unwrap_or(0);
    let limit = args["limit"].as_u64().unwrap_or(32);
    result["offset"] == offset && result["returned"].as_u64().is_some_and(|n| n <= limit)
}
/// Match the actual provider/JSON-RPC boundaries, retaining only completed
/// observations. A valid terminal may be a Stop without a proposed schedule.
fn journal(
    root: &Path,
    dir: &Path,
    report: &Value,
    source_context: &Value,
    req: &SourceScheduleResumeRequest,
) -> Result<History> {
    let directory = within(root, dir)?;
    let mut records = Vec::new();
    for e in fs::read_dir(&directory).map_err(|_| bad("prior turn journal absent"))? {
        let e = e.map_err(|_| bad("prior turn journal entry unreadable"))?;
        let name = e.file_name().to_string_lossy().into_owned();
        let seq = name
            .strip_suffix(".json")
            .and_then(|s| s.parse::<u64>().ok())
            .ok_or_else(|| bad("prior turn journal has incomplete or unexpected record"))?;
        require(
            seq > 0 && name == format!("{seq:06}.json"),
            "prior turn journal sequence leaf differs",
        )?;
        records.push((seq, e.path()));
    }
    records.sort_by_key(|(s, _)| *s);
    require(!records.is_empty(), "prior turn journal empty")?;
    let provider_receipts = arr(&report["provider_http_receipts"])?;
    let mut provider_turn = 0usize;
    let mut pending_provider: Option<Value> = None;
    let mut pending_tool: Option<Value> = None;
    let mut history = History {
        observations: vec![],
        cad_requests: vec![],
        last_schedule: None,
        max_rpc: 0,
        consumed: 0,
    };
    let mut started = false;
    let mut planned = false;
    let mut terminal = false;
    let mut ids = BTreeSet::new();
    let mut admitted = BTreeMap::<u32, Value>::new();
    let events = arr(&report["mcp_journal"]["events"])?;
    for (i, (seq, path)) in records.into_iter().enumerate() {
        require(
            seq == i as u64 + 1 && !terminal,
            "prior turn journal has gap or records after terminal",
        )?;
        let v = read_json(root, &path, RECEIPT_BYTES)?;
        require(
            v["schema"] == "tomoai.local-turn-progress/1"
                && v["sequence"] == seq
                && v["automatic_replay_authorized"] == false,
            "prior turn journal framing differs",
        )?;
        let d = &v["data"];
        match string(&v["event"])? {
            "run_started" => {
                require(
                    seq == 1
                        && !started
                        && hash(string(&d["original"])?.as_bytes()) == req.prompt_sha256
                        && d["provider"] == req.provider
                        && d["model"] == req.model
                        && d["task_token_ceiling"] == req.total_token_budget,
                    "prior provider task binding differs",
                )?;
                started = true;
            }
            "provider_started" => {
                require(
                    started
                        && !planned
                        && pending_provider.is_none()
                        && pending_tool.is_none()
                        && d["turn"] == provider_turn + 1
                        && d["state"] == "in_flight_unknown"
                        && d["reported_usage"].is_null()
                        && value_pin(&d["wire_sha256"])
                        && number(&d["wire_bytes"])? > 0,
                    "prior provider start is unmatched or invalid",
                )?;
                let f = json_from_string(&d["frame"])?;
                require(
                    hash(string(&f["original"])?.as_bytes()) == req.prompt_sha256
                        && f["cad_drawing"] == *source_context,
                    "prior provider source frame differs",
                )?;
                pending_provider = Some(d.clone());
            }
            "provider_finished" => {
                let start = pending_provider
                    .take()
                    .ok_or_else(|| bad("prior provider finish has no matching start"))?;
                let r = &d["receipt"];
                require(
                    d["turn"] == provider_turn + 1
                        && d["turn"] == start["turn"]
                        && d["fault"].is_null()
                        && r["state"] == "valid_reply"
                        && r["usage_complete"] == true
                        && r["provider"] == req.provider
                        && r["requested_model"] == req.model
                        && r["request_sha256"] == start["wire_sha256"]
                        && r["request_bytes"] == start["wire_bytes"]
                        && value_pin(&r["wire_sha256"])
                        && provider_receipts.get(provider_turn) == Some(r),
                    "prior provider response or usage is not completely bound",
                )?;
                history.consumed = history
                    .consumed
                    .checked_add(number(&r["reported_usage"]["total_tokens"])?)
                    .ok_or_else(|| bad("prior provider usage overflow"))?;
                require(
                    d["total_reported_tokens"] == history.consumed,
                    "prior cumulative provider usage differs",
                )?;
                let reply = json_from_string(&d["reply"])?;
                if reply["type"] == "level_schedule" {
                    history.last_schedule = Some(reply);
                }
                provider_turn += 1;
            }
            "tool_started" => {
                require(
                    started && !planned && pending_provider.is_none() && pending_tool.is_none(),
                    "prior tool start interrupted",
                )?;
                let f = json_from_string(&d["frame"])?;
                require(f["jsonrpc"] == "2.0", "prior tool frame invalid")?;
                if !f["id"].is_null() {
                    let n = u32::try_from(number(&f["id"])?)
                        .map_err(|_| bad("prior tool receipt id out of range"))?;
                    require(n > 0 && ids.insert(n), "prior tool receipt id reused")?;
                    history.max_rpc = history.max_rpc.max(n);
                }
                let allowed = match f["method"].as_str() {
                    Some("initialize" | "notifications/initialized" | "tools/list") => true,
                    Some("tools/call") => matches!(
                        f["params"]["name"].as_str(),
                        Some("tomoai_ask" | "tomoai_get_skill" | "tomoai_inspect_cad_region")
                    ),
                    _ => false,
                };
                require(allowed, "prior source phase contains non-source tool")?;
                pending_tool = Some(f);
            }
            "tool_finished" => {
                let f = pending_tool
                    .take()
                    .ok_or_else(|| bad("prior tool finish has no matching start"))?;
                if f["id"].is_null() {
                    require(
                        d["response"].is_null() && f["method"] == "notifications/initialized",
                        "prior notification response differs",
                    )?;
                    continue;
                }
                let result = json_from_string(&d["response"])?;
                require(
                    result["jsonrpc"] == "2.0" && result["id"] == f["id"],
                    "prior tool response id differs",
                )?;
                if f["params"]["name"] == "tomoai_inspect_cad_region" {
                    let id = number(&f["id"])? as u32;
                    let args_sha = hash(
                        &serde_json::to_vec(&f["params"]["arguments"]).expect("tool args JSON"),
                    );
                    require(
                        events.iter().any(|e| {
                            e["event"] == "mcp_tool_attempt"
                                && e["receipt_id"] == id
                                && e["args_sha256"] == args_sha
                        }),
                        "prior source query arguments not bound in terminal journal",
                    )?;
                    history.cad_requests.push(args_sha);
                    if result["result"]["isError"] == false {
                        let observed = &result["result"]["structuredContent"];
                        require(
                            same_source_observation(observed, &req.source_sha256)
                                && query_matches_args(&f["params"]["arguments"], observed),
                            "prior source query observation is not same-source",
                        )?;
                        if observed["schema"] == "tomoai.dwg-reference-set-catalog/1"
                            || observed["reference_set"].is_object()
                        {
                            let pin = if observed["schema"] == "tomoai.dwg-reference-set-catalog/1"
                            {
                                &observed["manifest_sha256"]
                            } else {
                                &observed["reference_set"]["manifest_sha256"]
                            };
                            require(
                                pin == &source_context["reference_set"]["manifest_sha256"],
                                "prior reference set observation not bound to source context",
                            )?;
                        }
                        let digest =
                            hash(&serde_json::to_vec(observed).expect("source observation JSON"));
                        require(
                            events.iter().any(|e| {
                                e["event"] == "cad_region_observed"
                                    && e["receipt_id"] == id
                                    && e["result_sha256"] == digest
                            }),
                            "prior source result is not bound in terminal journal",
                        )?;
                        if observed["schema"] == "tomoai.cad-axis-registration-candidates/1" {
                            let a = observed["source_receipt_ids"][0]
                                .as_u64()
                                .and_then(|n| u32::try_from(n).ok())
                                .and_then(|n| admitted.get(&n));
                            let b = observed["source_receipt_ids"][1]
                                .as_u64()
                                .and_then(|n| u32::try_from(n).ok())
                                .and_then(|n| admitted.get(&n));
                            if observed["state"]
                                != "same_run_distinct_source_curve_receipts_required"
                            {
                                let (a, b) = (
                                    a.ok_or_else(|| bad("prior axis first receipt missing"))?,
                                    b.ok_or_else(|| bad("prior axis second receipt missing"))?,
                                );
                                require(
                                    observed["source_observation_sha256"]
                                        == json!([
                                            hash(&serde_json::to_vec(a).unwrap()),
                                            hash(&serde_json::to_vec(b).unwrap())
                                        ]),
                                    "prior axis source observations differ",
                                )?;
                            }
                        }
                        if observed["schema"] == "tomoai.cad-recalled-observation/1"
                            && observed["state"] == "available"
                        {
                            let old = observed["original_receipt_id"]
                                .as_u64()
                                .and_then(|n| u32::try_from(n).ok())
                                .and_then(|n| admitted.get(&n))
                                .ok_or_else(|| {
                                    bad("prior recalled observation missing original receipt")
                                })?;
                            require(
                                old["schema"] == "tomoai.cad-region-evidence/1"
                                    && observed["original_observation_sha256"]
                                        == hash(&serde_json::to_vec(old).unwrap()),
                                "prior recalled original observation differs",
                            )?;
                            if let Some(rows) = observed["selected_rows"].as_array() {
                                let original =
                                    old["rows"].as_array().or_else(|| old["labels"].as_array());
                                let mut metadata = old.clone();
                                if let Some(obj) = metadata.as_object_mut() {
                                    obj.remove("rows");
                                    obj.remove("labels");
                                }
                                require(
                                    observed["observation_metadata"] == metadata
                                        && rows.iter().all(|r| {
                                            r["row_index"]
                                                .as_u64()
                                                .and_then(|n| n.checked_sub(1))
                                                .and_then(|n| {
                                                    original.and_then(|v| v.get(n as usize))
                                                })
                                                == Some(&r["row"])
                                        }),
                                    "prior recalled selected row differs",
                                )?;
                            } else {
                                require(
                                    observed["observation"] == *old,
                                    "prior recalled full page differs",
                                )?;
                            }
                        }
                        if observed["schema"] == "tomoai.cad-elevation-candidates/1" {
                            use crate::local_cad_region::cad_elevation_candidates::{
                                summarize, Request,
                            };
                            let q: Request = serde_json::from_value(
                                f["params"]["arguments"].clone(),
                            )
                            .map_err(|_| bad("prior elevation candidate request differs"))?;
                            let retained = admitted
                                .iter()
                                .map(|(k, v)| (u64::from(*k), v.clone()))
                                .collect();
                            require(q.valid() && summarize(&req.source_sha256,&retained,&q)==*observed,"prior elevation candidates differ from actual retained source receipts")?;
                        }
                        admitted.insert(id, observed.clone());
                        history.observations.push((id, observed.clone()));
                    }
                }
            }
            "schedule_evidence_review" => require(
                started && !planned && pending_provider.is_none() && pending_tool.is_none(),
                "prior schedule review interrupted",
            )?,
            "planning_finished" => {
                require(
                    started
                        && !planned
                        && pending_provider.is_none()
                        && pending_tool.is_none()
                        && d["candidate"].is_null()
                        && d["journal"] == report["mcp_journal"]
                        && d["outcome"] == report["outcome"],
                    "prior source planning terminal differs",
                )?;
                planned = true;
            }
            "run_finished" => {
                require(
                    planned && pending_provider.is_none() && pending_tool.is_none() && d == report,
                    "prior source run terminal differs",
                )?;
                terminal = true;
            }
            _ => {
                return Err(bad(
                    "prior journal contains unsupported or native execution event",
                ))
            }
        }
    }
    require(
        started
            && planned
            && terminal
            && provider_turn == provider_receipts.len()
            && provider_turn > 0
            && provider_turn as u64 == number(&report["provider_boundary_attempts"])?
            && history.consumed == number(&report["total_reported_tokens"])?,
        "prior source journal incomplete or usage differs",
    )?;
    Ok(history)
}

/// Match admitted compact prefixes to actual retained native query receipts.
fn native_query_matches(
    root: &Path,
    raw: &Value,
    raw_bytes: &[u8],
    result: &Value,
    overview: &Value,
    source_sha: &str,
    native_sha: &str,
) -> Result<bool> {
    if raw["schema"] != "tomo.dwg-reference-projection/1"
        || raw["source_version"] != overview["source_version"]
        || raw["source_units"] != overview["source_units"]
        || raw["source_bounds_xy"] != overview["source_bounds_xy"]
        || raw["admitted_rows"] != overview["admitted_rows"]
    {
        return Ok(false);
    }
    if result["kind"] == "visual" {
        if result["reference_set"].is_object() {
            let reference = &result["reference_set"];
            if reference["source_sha256"] != source_sha
                || reference["native_sha256"] != native_sha
                || result["image"]["reference_set"] != *reference
            {
                return Ok(false);
            }
            let manifest_raw = bytes(
                root,
                &root.join("projections/reference-set.manifest.json"),
                NATIVE_REPORT_BYTES,
            )?;
            let m = crate::cad_reference_set_reader::cold_manifest(
                &manifest_raw,
                string(&reference["manifest_sha256"])?,
                source_sha,
                native_sha,
            )?;
            let name = string(&reference["local_image_leaf"])?;
            if Path::new(name).file_name().and_then(|n| n.to_str()) != Some(name)
                || name.contains(['/', '\\', ':'])
            {
                return Ok(false);
            }
            let image = bytes(root, &root.join("projections").join(name), IMAGE_BYTES)?;
            return Ok(raw["region_xy"] == result["region_xy"]
                && raw["pixel_mapping"] == result["image"]["pixel_mapping"]
                && raw["width"] == result["image"]["width"]
                && raw["height"] == result["image"]["height"]
                && hash(&image) == result["image"]["native_png_sha256"]
                && crate::cad_reference_set_reader::cold_sheet_matches(
                    &m, reference, raw_bytes, raw, &image,
                )?);
        }

        if raw["region_xy"] != result["region_xy"]
            || raw["pixel_mapping"] != result["image"]["pixel_mapping"]
            || raw["width"] != result["image"]["width"]
            || raw["height"] != result["image"]["height"]
        {
            return Ok(false);
        }
        let p = artifact_path(root, &raw["png_out"])?;
        return Ok(hash(&bytes(root, &p, IMAGE_BYTES)?) == result["image"]["native_png_sha256"]);
    }
    if result["kind"] == "source_unlocated_elevations" {
        let p = &raw["source_evidence"];
        let page = &p["unlocated_elevation_page"];
        return Ok(p["kind_filter"] == "unlocated_elevations"
            && p["region_xy"].is_null()
            && result["region_xy"].is_null()
            && page["eligible_source_rows"] == result["unlocated_elevation_label_count"]
            && arr(&page["rows"])
                .ok()
                .zip(arr(&result["labels"]).ok())
                .is_some_and(|(native, rows)| native.starts_with(rows)));
    }
    if raw["region_xy"] != result["region_xy"] {
        return Ok(false);
    }
    let page = match result["kind"].as_str() {
        Some("source_evidence") => {
            let p = &raw["source_evidence"];
            if p["kind_filter"] != result["evidence_kind"]
                || p["selected_root_handle_hex"] != result["selected_root_handle_hex"]
                || p["layer_filter"] != result["layer"]
                || p["eligible_region_rows"] != result["region_candidate_rows"]
                || (result["sheet_search"].is_object()
                    && (p["annotation_text_filter"] != result["sheet_search"]["text_contains"]
                        || p["eligible_annotation_rows_before_text_filter"]
                            != result["sheet_search"]
                                ["eligible_annotation_rows_before_text_filter"]))
            {
                return Ok(false);
            }
            p
        }
        Some("geometry") => &raw["page"],
        Some("annotations") => &raw["presentation"]["annotation_page"],
        _ => return Ok(false),
    };
    Ok(arr(&page["rows"])
        .ok()
        .zip(arr(&result["rows"]).ok())
        .is_some_and(|(native, rows)| native.starts_with(rows)))
}
fn verify_native_observations(
    root: &Path,
    overview: &Value,
    observations: &[(u32, Value)],
    source_sha: &str,
    native_sha: &str,
) -> Result<()> {
    let mut files = fs::read_dir(root.join("projections"))
        .map_err(|_| bad("prior native source projection directory absent"))?
        .filter_map(|e| e.ok())
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.starts_with("query-") && n.ends_with(".json")
        })
        .map(|e| e.path())
        .collect::<Vec<_>>();
    files.sort();
    let mut position = 0;
    for (_, observed) in observations {
        if observed["schema"] == "tomoai.dwg-reference-set-catalog/1" {
            let pin = string(&observed["manifest_sha256"])?;
            let raw = bytes(
                root,
                &root.join("projections/reference-set.manifest.json"),
                NATIVE_REPORT_BYTES,
            )?;
            let m =
                crate::cad_reference_set_reader::cold_manifest(&raw, pin, source_sha, native_sha)?;
            let q = crate::cad_reference_set_reader::CatalogQuery {
                kind: "reference_set_catalog".into(),
                offset: usize::try_from(number(&observed["offset"])?)
                    .map_err(|_| bad("catalog offset"))?,
                limit: usize::try_from(number(&observed["limit"])?)
                    .map_err(|_| bad("catalog limit"))?,
            };
            require(
                crate::cad_reference_set_reader::catalog_from_manifest(&m, pin, &q)? == *observed,
                "prior reference catalog differs from retained manifest",
            )?;
            continue;
        }
        if observed["schema"] == "tomoai.cad-axis-registration-candidates/1"
            || observed["schema"] == "tomoai.cad-recalled-observation/1"
            || observed["schema"] == "tomoai.cad-elevation-candidates/1"
        {
            continue;
        }
        let mut matched = false;
        while let Some(p) = files.get(position) {
            position += 1;
            let raw_bytes = bytes(root, p, NATIVE_REPORT_BYTES)?;
            let raw = parse(&raw_bytes, NATIVE_REPORT_BYTES)?;
            if native_query_matches(
                root, &raw, &raw_bytes, observed, overview, source_sha, native_sha,
            )? {
                matched = true;
                break;
            }
        }
        require(
            matched,
            "prior admitted CAD observation has no matching retained native query receipt",
        )?;
    }
    Ok(())
}
pub fn load_source_schedule_resume(
    req: &SourceScheduleResumeRequest,
) -> Result<SourceScheduleResume> {
    require(
        req.prior_root.is_absolute(),
        "explicit prior source run root required",
    )?;
    let root =
        fs::canonicalize(&req.prior_root).map_err(|_| bad("prior source run unavailable"))?;
    let professional = within(&root, &root.join("professional"))?;
    let contract_path = professional.join("resume-contract.json");
    require(contract_path.is_file(),"prior source-only run lacks immutable resume contract; cannot verify original carrier and grants")?;
    let contract = pinned_json(
        &root,
        &contract_path,
        &req.prior_contract_sha256,
        RECEIPT_BYTES,
    )?;
    let expected = json!({"schema":"tomoai.source-schedule-resume-contract/1","source_sha256":req.source_sha256,
        "prompt_sha256":req.prompt_sha256,"native_sha256":req.native_sha256,"curl_sha256":req.curl_sha256,
        "provider":req.provider,"provider_local_port":req.provider_local_port,"model":req.model,"supervisor_provider":req.supervisor_provider,"supervisor_local_port":req.supervisor_local_port,"supervisor_model":req.supervisor_model,"supervisor_vision_documentation":req.supervisor_vision_documentation,"logical_output_token_ceiling":req.logical_output_token_ceiling,
        "derived_text":true,"derived_image_vision":true,"supervisor_review":true,"public_research":false,"project_write_authorized":false,
        "total_token_budget":req.total_token_budget,"time_budget_seconds":req.time_budget_seconds,"max_rounds":req.max_rounds,
        "operator_unit_assumption":req.operator_unit_assumption});
    require(
        expected
            .as_object()
            .unwrap()
            .iter()
            .all(|(k, v)| contract.get(k) == Some(v)),
        "prior immutable source continuation contract differs from current authorized task",
    )?;
    let started = read_json(&root, &professional.join("started.json"), RECEIPT_BYTES)?;
    let complete = pinned_json(
        &root,
        &professional.join("complete.json"),
        &req.prior_complete_sha256,
        RECEIPT_BYTES,
    )?;
    let schedule_path = professional.join("schedule.json");
    let schedule = pinned_json(
        &root,
        &schedule_path,
        &req.prior_schedule_sha256,
        RECEIPT_BYTES,
    )?;
    require(
        started["schema"] == "tomoai.progressive-dwg-started/1"
            && started["resume_contract_sha256"] == req.prior_contract_sha256
            && started["original_prompt_sha256"] == req.prompt_sha256
            && started["source_sha256"] == req.source_sha256
            && started["project_write_authorized"] == false
            && started["total_token_budget"] == req.total_token_budget
            && started["time_budget_seconds"] == req.time_budget_seconds
            && started["max_rounds"] == req.max_rounds,
        "prior source start contract binding differs",
    )?;
    let workflow = &complete["progressive_floor_workflow"];
    require(
        complete["schema"] == "tomoai.compatible-dual-run/1"
            && complete["resume_contract_sha256"] == req.prior_contract_sha256
            && complete["source_continuation"].is_null()
            && matches!(
                complete["state"].as_str(),
                Some(
                    "schedule_not_ready"
                        | "schedule_evidence_incomplete"
                        | "time_budget"
                        | "token_budget"
                        | "cancelled"
                )
            )
            && complete["actual_geometry_generated"] == false
            && complete["latest_verified_native"].is_null()
            && complete["last_supervisor_review"].is_null()
            && complete["supervisor_accepted"] == false
            && complete["token_usage_complete"] == true
            && complete["project_write_authorized"] == false
            && complete["automatic_replay_authorized"] == false
            && complete["total_token_budget"] == req.total_token_budget
            && complete["time_budget_seconds"] == req.time_budget_seconds
            && complete["max_rounds"] == req.max_rounds
            && complete["supervisor_provider"] == req.supervisor_provider
            && complete["supervisor_model"] == req.supervisor_model
            && workflow["source_unchanged"] == true
            && workflow["accepted_floors"] == json!([])
            && workflow["registration_revisions"] == json!([])
            && workflow["schedule_receipt_sha256"] == req.prior_schedule_sha256,
        "prior terminal is not a completed source-only task with known usage",
    )?;
    let stages = arr(&complete["stage_receipts"])?;
    require(
        stages.len() == 1
            && stages[0]["stage"] == "level_schedule"
            && stages[0]["native_geometry_generated"] == false
            && stages[0]["builder_receipt_sha256"] == req.prior_schedule_sha256
            && same_path(
                &root,
                &schedule_path,
                &artifact_path(&root, &stages[0]["builder_receipt"])?,
            )?,
        "prior source-only stage receipt differs",
    )?;
    let report = &schedule["provider_report"];
    let context = &schedule["source_observation"];
    require(
        schedule["schema"] == "tomoai.dwg-level-schedule-agent/1"
            && schedule["source_unchanged"] == true
            && schedule["actual_geometry_generated"] == false
            && schedule["project_write_authorized"] == false
            && schedule["automatic_replay_authorized"] == false
            && report["actual_geometry_generated"] == false
            && report["prepared_draft"].is_null()
            && report["native_draft"].is_null()
            && report["execution_authorized"] == false
            && report["automatic_replay_authorized"] == false
            && report["token_usage_complete"] == true
            && report["provider_streams_complete"] == true
            && report["all_provider_responses_admitted"] == true
            && report["provider"] == req.provider
            && context["schema"] == "tomoai.local-cad-drawing-context/1"
            && context["source_sha256"] == req.source_sha256
            && context["operator_unit_assumption"] == json!(req.operator_unit_assumption)
            && context["measurement_verified"] == false
            && complete["cad_source_observation"] == *context
            && report["local_reference_images"]["cad_drawing"] == *context
            && report["local_reference_images"]["original_prompt_sha256"] == req.prompt_sha256,
        "prior source planning report/identity differs",
    )?;
    let source_root = within(&root, &professional.join("schedule/cad-source"))?;
    require(
        read_json(
            &source_root,
            &source_root.join("level-schedule-result.json"),
            RECEIPT_BYTES,
        )? == schedule
            && read_json(
                &source_root,
                &source_root.join("source-observation.json"),
                RECEIPT_BYTES,
            )? == *context,
        "retained local source report differs from terminal",
    )?;
    let overview_path = artifact_path(&source_root, &schedule["local_overview_receipt"]["path"])?;
    let overview_sha = string(&schedule["local_overview_receipt"]["sha256"])?;
    let overview = pinned_json(
        &source_root,
        &overview_path,
        overview_sha,
        NATIVE_REPORT_BYTES,
    )?;
    require(
        overview["schema"] == "tomo.dwg-reference-projection/1"
            && overview["source_units"] == context["source_units"]
            && overview["source_version"] == context["source_version"]
            && overview["source_bounds_xy"] == context["source_bounds_xy"]
            && overview["region_xy"] == context["presentation_bounds_xy"]
            && overview["admitted_rows"] == context["admitted_exact_rows"],
        "retained overview source metadata differs",
    )?;
    let images = initial_images(&source_root, &schedule)?;
    let image_pins = json!(images.iter().map(|(_, p)| p).collect::<Vec<_>>());
    let report_images = arr(&report["local_reference_images"]["images"])?;
    require(
        report_images.len() == images.len()
            && report_images
                .iter()
                .zip(&images)
                .all(|(r, (_, p))| r["encoded_sha256"] == *p),
        "prior provider image admission differs",
    )?;
    let provider_receipts = arr(&report["provider_http_receipts"])?;
    require(
        provider_receipts.iter().all(|r| {
            r["local_reference_image_count"] == images.len()
                && r["local_reference_image_sha256"] == image_pins
        }),
        "prior provider initial image attachment pins differ",
    )?;
    let history = journal(
        &source_root,
        &source_root.join("turn-progress"),
        report,
        context,
        req,
    )?;
    require(
        complete["reported_tokens"] == history.consumed
            && stages[0]["builder_reported_tokens"] == history.consumed
            && stages[0]["builder_boundary_attempts"] == report["provider_boundary_attempts"]
            && stages[0]["builder_actual_remote_model_calls"]
                == report["actual_remote_model_calls"]
            && stages[0]["builder_mode"] == report["mode"],
        "prior source-only budget ledger differs",
    )?;
    verify_native_observations(
        &source_root,
        &overview,
        &history.observations,
        &req.source_sha256,
        &req.native_sha256,
    )?;
    let mut query_images = Vec::new();
    for row in arr(&schedule["local_query_images"])? {
        let native = artifact_path(&source_root, &row["native_path"])?;
        let transport = artifact_path(&source_root, &row["transport_path"])?;
        let tp = string(&row["transport_sha256"])?;
        let meta = &row["metadata"];
        require(
            row["source_sha256"] == req.source_sha256
                && row["native_png_sha256"] == meta["native_png_sha256"]
                && row["transport_sha256"] == meta["transport_sha256"]
                && provider_receipts.iter().any(|r| {
                    r["request_sha256"] == row["provider_request_sha256"]
                        && r["cad_query_image"] == *meta
                })
                && history.observations.iter().any(|(_, v)| {
                    v["kind"] == "visual"
                        && v["image"]["native_png_sha256"] == row["native_png_sha256"]
                        && v["region_xy"] == meta["region_xy"]
                }),
            "prior cropped image lacks actual same-run provider admission",
        )?;
        verify_image(&source_root, &native, &transport, &meta["transport"], tp)?;
        verify_native_projection(&source_root, &native, meta)?;
        query_images.push(row.clone());
    }
    // Every visual attachment in an admitted provider response needs its exact retained bytes.
    require(
        provider_receipts.iter().all(|r| {
            r["cad_query_image"].is_null()
                || query_images
                    .iter()
                    .any(|v| v["metadata"] == r["cad_query_image"])
        }),
        "prior provider crop bytes unavailable",
    )?;
    verify_current(
        &req.source,
        &req.source_sha256,
        crate::local_cad_source::MAX_LOCAL_DWG_SOURCE_BYTES,
    )?;
    verify_current(&req.native, &req.native_sha256, 256 * 1024 * 1024)?;
    verify_current(&req.curl, &req.curl_sha256, 64 * 1024 * 1024)?;
    Ok(SourceScheduleResume {
        prior_root: root,
        prior_complete_sha256: req.prior_complete_sha256.clone(),
        prior_schedule_sha256: req.prior_schedule_sha256.clone(),
        prior_contract_sha256: req.prior_contract_sha256.clone(),
        consumed_tokens: history.consumed,
        elapsed_ms: number(&complete["elapsed_ms"])?,
        total_token_budget: req.total_token_budget,
        time_budget_seconds: req.time_budget_seconds,
        max_rounds: req.max_rounds,
        prior_provider_attempts: number(&report["provider_boundary_attempts"])?,
        prior_remote_calls: report["actual_remote_model_calls"].as_u64(),
        prior_mode: string(&report["mode"])?.to_owned(),
        source_context: context.clone(),
        images,
        overview_path,
        overview_sha256: overview_sha.to_owned(),
        observations: history.observations,
        cad_request_sha256: history.cad_requests,
        query_images,
        last_partial_schedule: history.last_schedule,
        max_rpc_id: history.max_rpc,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_source_run_without_immutable_contract_cannot_resume() {
        let root = std::env::temp_dir().join(format!(
            "tomoai-missing-resume-contract-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(root.join("professional")).unwrap();
        let req = SourceScheduleResumeRequest {
            prior_root: root.clone(),
            prior_complete_sha256: "0".repeat(64),
            prior_schedule_sha256: "0".repeat(64),
            prior_contract_sha256: "0".repeat(64),
            source: root.join("a.dwg"),
            source_sha256: "0".repeat(64),
            prompt_sha256: "0".repeat(64),
            native: root.join("native"),
            native_sha256: "0".repeat(64),
            curl: root.join("curl"),
            curl_sha256: "0".repeat(64),
            provider: "local".into(),
            provider_local_port: None,
            model: "fixture".into(),
            supervisor_provider: "local".into(),
            supervisor_local_port: None,
            supervisor_model: "fixture".into(),
            supervisor_vision_documentation: None,
            logical_output_token_ceiling: None,
            operator_unit_assumption: None,
            total_token_budget: 1000,
            time_budget_seconds: 100,
            max_rounds: 2,
        };
        let err = load_source_schedule_resume(&req)
            .err()
            .expect("old run cannot be resumed");
        assert!(err.message.contains("lacks immutable resume contract"));
        assert!(!root.join("professional/resume-contract.json").exists());
        fs::remove_dir(root.join("professional")).unwrap();
        fs::remove_dir(root).unwrap();
    }

    /// Independent load of a genuine local first-segment fixture produced by
    /// the actual Professional runner, never a manufactured provider journal.
    #[test]
    #[ignore = "requires actual completed generic source-only fixture from local integrated protocol"]
    fn actual_completed_source_only_fixture_loads() {
        let path = |k| PathBuf::from(std::env::var_os(k).expect(k));
        let root = path("TOMOAI_RESUME_FIXTURE_ROOT");
        let source = path("TOMOAI_RESUME_FIXTURE_SOURCE");
        let native = path("TOMOAI_CAD_ARCH_NATIVE");
        let curl = path("TOMOAI_RESUME_FIXTURE_CURL");
        let p = root.join("professional");
        let c = read_json(
            &fs::canonicalize(&root).unwrap(),
            &p.join("resume-contract.json"),
            RECEIPT_BYTES,
        )
        .unwrap();
        let opt_string = |key: &str| c[key].as_str().map(str::to_owned);
        let opt_port = |key: &str| c[key].as_u64().map(|v| u16::try_from(v).unwrap());
        let req = SourceScheduleResumeRequest {
            prior_root: root.clone(),
            prior_complete_sha256: digest_file(&p.join("complete.json"), RECEIPT_BYTES as u64)
                .unwrap(),
            prior_schedule_sha256: digest_file(&p.join("schedule.json"), RECEIPT_BYTES as u64)
                .unwrap(),
            prior_contract_sha256: digest_file(
                &p.join("resume-contract.json"),
                RECEIPT_BYTES as u64,
            )
            .unwrap(),
            source_sha256: digest_file(&source, 8 * 1024 * 1024).unwrap(),
            source,
            prompt_sha256: string(&c["prompt_sha256"]).unwrap().into(),
            native_sha256: digest_file(&native, 256 * 1024 * 1024).unwrap(),
            native,
            curl_sha256: digest_file(&curl, 64 * 1024 * 1024).unwrap(),
            curl,
            provider: string(&c["provider"]).unwrap().into(),
            provider_local_port: opt_port("provider_local_port"),
            model: string(&c["model"]).unwrap().into(),
            supervisor_provider: string(&c["supervisor_provider"]).unwrap().into(),
            supervisor_local_port: opt_port("supervisor_local_port"),
            supervisor_model: string(&c["supervisor_model"]).unwrap().into(),
            supervisor_vision_documentation: opt_string("supervisor_vision_documentation"),
            logical_output_token_ceiling: c["logical_output_token_ceiling"].as_u64(),
            operator_unit_assumption: opt_string("operator_unit_assumption"),
            total_token_budget: number(&c["total_token_budget"]).unwrap(),
            time_budget_seconds: number(&c["time_budget_seconds"]).unwrap(),
            max_rounds: number(&c["max_rounds"]).unwrap(),
        };
        let retained =
            load_source_schedule_resume(&req).expect("actual source-only fixture must load");
        assert!(retained.prior_provider_attempts > 0 && retained.consumed_tokens > 0);
        assert!(!retained.observations.is_empty() && !retained.images.is_empty());
        assert_eq!(retained.source_context["source_sha256"], req.source_sha256);
        assert_eq!(
            digest_file(&p.join("complete.json"), RECEIPT_BYTES as u64).unwrap(),
            req.prior_complete_sha256
        );
        println!("actual source-only receipt loaded: {} provider attempts, {} tokens, {} observations, {} selected crop receipts, max RPC {}",retained.prior_provider_attempts,retained.consumed_tokens,retained.observations.len(),retained.query_images.len(),retained.max_rpc_id);
    }
}
