//! Pinned source-stage native accumulation; no checkpoint rekey or geometry replay.
use crate::{
    reference_runner::{
        digest_file,
        progressive_floor::{append_native_checkpoint, verify_append},
    },
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stage {
    component_draft_path: PathBuf,
    component_draft_sha256: String,
    checkpoint_path: PathBuf,
    checkpoint_sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    native: PathBuf,
    native_sha256: String,
    out: PathBuf,
    stages: Vec<Stage>,
}
fn bad(m: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, m)
}
fn read(path: &Path, pin: &str) -> Result<Value> {
    if digest_file(path, 128 * 1024 * 1024)? != pin {
        return Err(bad("source stage artifact pin differs"));
    }
    serde_json::from_slice(&fs::read(path).map_err(|_| bad("source stage artifact read"))?)
        .map_err(|_| bad("source stage artifact JSON"))
}
fn revision(cp: &Value) -> Result<u64> {
    let rev = cp["revision"]
        .as_u64()
        .ok_or_else(|| bad("native checkpoint revision"))?;
    if cp["cursor"].as_u64() != cp["edits"].as_array().map(|a| a.len() as u64) {
        return Err(bad("native stage must identify current history head"));
    }
    Ok(rev)
}
fn graph(cp: &Value) -> Result<&Value> {
    cp["edits"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .find_map(|e| e.get("document").filter(|d| d.is_object()))
        .ok_or_else(|| bad("actual native stage graph unavailable"))
}
fn row<'a>(graph: &'a Value, key: &str, id: &Value) -> Result<&'a Value> {
    graph[key]
        .as_array()
        .into_iter()
        .flatten()
        .find(|r| r["id"] == *id)
        .ok_or_else(|| bad("native stage occurrence identity absent"))
}
fn bindings(draft: &Value, cp: &Value) -> Result<Vec<Value>> {
    let graph = graph(cp)?;
    let rows = draft["accepted_component_candidates"]
        .as_array()
        .ok_or_else(|| bad("source logical stage candidates"))?;
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for c in rows {
        if c["native_binding_verified"] != true {
            return Err(bad(
                "source stage logical component native binding not verified",
            ));
        }
        let id = c["component_id"]
            .as_str()
            .ok_or_else(|| bad("logical component ID"))?;
        let occurrences = c["native_occurrences"]
            .as_array()
            .filter(|r| r.len() as u64 == c["native_part_count"].as_u64().unwrap_or(0))
            .ok_or_else(|| bad("actual native stage occurrence count"))?;
        for o in occurrences {
            let path = o["instance_path"]
                .as_array()
                .filter(|p| p.len() == 1)
                .ok_or_else(|| bad("source-stage root occurrence path"))?;
            let inst = row(graph, "instances", &path[0])?;
            let def = row(graph, "definitions", &o["definition_id"])?;
            let obj = row(graph, "objects", &o["object_id"])?;
            if inst["definition"] != def["id"]
                || inst["metre_transform"] != o["metre_transform"]
                || !def["members"]
                    .as_array()
                    .is_some_and(|m| m.contains(&obj["id"]))
            {
                return Err(bad(
                    "actual source stage native transform or member differs",
                ));
            }
            let entity = &obj["geometry"]["entity"];
            let archive: Value = serde_json::from_str(
                entity["archive"]
                    .as_str()
                    .ok_or_else(|| bad("actual source stage body archive"))?,
            )
            .map_err(|_| bad("actual body archive JSON"))?;
            if entity["kind"] != "body"
                || archive["schema"] != "tomo.brep/2"
                || archive["id"] != o["source_body_id"]
                || !seen.insert(json!([path, obj["id"]]).to_string())
            {
                return Err(bad("actual stage body identity or duplicate occurrence"));
            }
            out.push(json!({"component_id":id,"source_body_id":o["source_body_id"],"source_object_id":obj["id"],"source_instance_path":path,"actual_body_id":o["source_body_id"],"actual_object_id":obj["id"],"actual_instance_path":path,"identity_verified":true}));
        }
    }
    Ok(out)
}
pub fn run_append_request(raw: &[u8]) -> Result<Value> {
    let req: Request = serde_json::from_value(
        crate::request::strict_json_bounded(raw, 1024 * 1024)
            .map_err(|_| bad("progressive source append JSON"))?,
    )
    .map_err(|_| bad("progressive source append fields"))?;
    if req.schema != "tomoai.dxf-progressive-component-draft-request/1"
        || req.stages.is_empty()
        || !req.out.is_absolute()
        || digest_file(&req.native, 256 * 1024 * 1024)? != req.native_sha256
    {
        return Err(bad("progressive source append request or carrier"));
    }
    fs::create_dir(&req.out).map_err(|_| bad("fresh progressive source output"))?;
    let mut current: Option<(PathBuf, String, Value)> = None;
    let mut original = Vec::<(Value, Vec<Value>)>::new();
    let mut stage_rows = Vec::new();
    let mut append_rows = Vec::new();
    let mut logical = BTreeSet::new();
    for (i, s) in req.stages.iter().enumerate() {
        let d = read(&s.component_draft_path, &s.component_draft_sha256)?;
        let source = read(&s.checkpoint_path, &s.checkpoint_sha256)?;
        if d["schema"] != "tomoai.dxf-component-draft/1"
            || d["native_geometry_written"] != true
            || d["native_checkpoint_sha256"] != s.checkpoint_sha256
            || d["native_result"]["native_document"]["native_graph_verified"] != true
        {
            return Err(bad(
                "stage source receipt does not own exact native checkpoint",
            ));
        }
        for c in d["accepted_component_candidates"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if !logical.insert(
                c["component_id"]
                    .as_str()
                    .ok_or_else(|| bad("logical component ID"))?
                    .to_owned(),
            ) {
                return Err(bad("duplicate logical source component across stages"));
            }
        }
        revision(&source)?;
        let before_bindings = bindings(&d, &source)?;
        let stage_id = format!("stage-{}", &s.component_draft_sha256[..16]);
        if let Some((old_path, old_sha, old_cp)) = current.take() {
            let dir = req.out.join(format!("append-{:03}", i + 1));
            fs::create_dir(&dir).map_err(|_| bad("fresh native append evidence directory"))?;
            let output = dir.join("accumulated.checkpoint.json");
            let expected = revision(&old_cp)?;
            let native_receipt = append_native_checkpoint(
                &req.native,
                &req.native_sha256,
                &old_path,
                &old_sha,
                expected,
                &s.checkpoint_path,
                &s.checkpoint_sha256,
                &output,
                &dir,
                &BTreeSet::new(),
            )?;
            let pin = digest_file(&output, 128 * 1024 * 1024)?;
            let after = read(&output, &pin)?;
            verify_append(&old_cp, &source, &after, &BTreeSet::new())?;
            if native_receipt["schema"] != "tomo.cli.document-append-receipt/1"
                || native_receipt["ok"] != true
                || native_receipt["base_revision"] != expected
                || native_receipt["revision"] != expected + 1
                || native_receipt["target_sha256"] != old_sha
                || native_receipt["source_sha256"] != s.checkpoint_sha256
                || native_receipt["source_revision"] != revision(&source)?
                || native_receipt["checkpoint_sha256"] != pin
            {
                return Err(bad("actual native append receipt identity differs"));
            }
            let receipt_path = dir.join("append.stdout.json");
            append_rows.push(json!({"path":receipt_path,"sha256":digest_file(&receipt_path,65536)?,"source_checkpoint_sha256":s.checkpoint_sha256,"target_before_sha256":old_sha,"successor_checkpoint_sha256":pin,"successor_checkpoint_path":output,"actual_prior_graph_and_history_preserved":true,"native_revision":expected+1}));
            current = Some((output, pin, after));
        } else {
            current = Some((
                s.checkpoint_path.clone(),
                s.checkpoint_sha256.clone(),
                source,
            ));
        }
        let after = &current.as_ref().unwrap().2;
        if bindings(&d, after)? != before_bindings {
            return Err(bad("source stage occurrence mapping not preserved"));
        }
        for (prior, old_bindings) in &original {
            if bindings(prior, after)? != *old_bindings {
                return Err(bad("prior source stage occurrence mapping changed"));
            }
        }
        stage_rows.push(json!({"stage_id":stage_id,"component_draft_path":s.component_draft_path,"component_draft_sha256":s.component_draft_sha256,"checkpoint_path":s.checkpoint_path,"checkpoint_sha256":s.checkpoint_sha256,"source_collection_sha256":d["source_collection_sha256"],"occurrence_bindings":before_bindings}));
        original.push((d, before_bindings));
    }
    for s in &req.stages {
        if digest_file(&s.checkpoint_path, 128 * 1024 * 1024)? != s.checkpoint_sha256
            || digest_file(&s.component_draft_path, 128 * 1024 * 1024)? != s.component_draft_sha256
        {
            return Err(bad("original source stage changed"));
        }
    }
    let (path, pin, cp) = current.unwrap();
    let count = stage_rows
        .iter()
        .map(|r| r["occurrence_bindings"].as_array().unwrap().len())
        .sum::<usize>();
    let v = json!({"schema":"tomoai.dxf-progressive-component-draft/1","stages":stage_rows,"append_receipts":append_rows,"native_checkpoint_path":path,"native_checkpoint_sha256":pin,"native_revision":revision(&cp)?,"native_graph_verified":true,"actual_native_occurrence_count":count,"logical_component_count":logical.len(),"source_stages_unchanged":true,"provider_calls":0,"physical_registration_verified":false,"measurement_verified":false});
    fs::write(
        req.out.join("progressive-component-draft.json"),
        serde_json::to_vec(&v).map_err(|_| bad("progressive source receipt encoding"))?,
    )
    .map_err(|_| bad("progressive source receipt write"))?;
    Ok(v)
}
