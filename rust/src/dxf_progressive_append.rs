//! Pinned source-stage native accumulation; no checkpoint rekey or geometry replay.
use crate::{
    reference_runner::{
        digest_file,
        progressive_floor::{append_native_checkpoint, verify_append},
        read_checkpoint,
    },
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
#[derive(Clone, Deserialize, Serialize)]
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
    #[serde(default)]
    prior: Option<Prior>,
    #[serde(default)]
    retire_source_annotation_slabs: bool,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Prior {
    receipt_path: PathBuf,
    receipt_sha256: String,
}
fn annotation_slab(c: &Value) -> bool {
    c["class"] == "slab"
        && c["source_segment_references"].as_array().is_some_and(|rs| {
            !rs.is_empty()
                && rs.iter().all(|r| {
                    r["layer"].as_str().is_some_and(|l| {
                        l.contains("板厚")
                            || l.to_ascii_lowercase().contains("slab-thickness")
                            || l.to_ascii_lowercase().contains("slab_thickness")
                    })
                })
        })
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
#[path = "dxf_source_replacement_review.rs"]
mod source_replacement_review;
#[cfg(not(target_arch = "wasm32"))]
pub use source_replacement_review::run_case_successor_export;
pub use source_replacement_review::{
    run_replacement_apply, run_replacement_catalog_apply, run_replacement_catalog_prepare,
    run_replacement_prepare,
};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use source_replacement_review::{
    source_replacement_tool_schema, SOURCE_REPLACEMENT_TOOL,
};
#[cfg(not(target_arch = "wasm32"))]
pub use source_replacement_review::{PendingSourceReplacement, SourceReplacementSession};
pub fn run_append_request(raw: &[u8]) -> Result<Value> {
    run_append(raw, None)
}
fn run_append(raw: &[u8], approved: Option<&Value>) -> Result<Value> {
    let req: Request = serde_json::from_value(
        crate::request::strict_json_bounded(raw, 1024 * 1024)
            .map_err(|_| bad("progressive source append JSON"))?,
    )
    .map_err(|_| bad("progressive source append fields"))?;
    if req.schema != "tomoai.dxf-progressive-component-draft-request/1"
        || (req.stages.is_empty() && req.prior.is_none())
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
    let mut retired = Vec::<Value>::new();
    let mut corrections = Vec::<Value>::new();
    let mut selected_replacement = approved.cloned();
    if let Some(prior) = &req.prior {
        let receipt = read(&prior.receipt_path, &prior.receipt_sha256)?;
        if receipt["schema"] != "tomoai.dxf-progressive-component-draft/1"
            || receipt["native_graph_verified"] != true
        {
            return Err(bad("prior cumulative source receipt"));
        }
        let path = PathBuf::from(
            receipt["native_checkpoint_path"]
                .as_str()
                .ok_or_else(|| bad("prior checkpoint path"))?,
        );
        let pin = receipt["native_checkpoint_sha256"]
            .as_str()
            .ok_or_else(|| bad("prior checkpoint pin"))?
            .to_owned();
        let before = read_checkpoint(&path, &pin)?;
        let revision_before = revision(&before)?;
        stage_rows = receipt["stages"]
            .as_array()
            .ok_or_else(|| bad("prior stages"))?
            .clone();
        append_rows = receipt["append_receipts"]
            .as_array()
            .ok_or_else(|| bad("prior append receipts"))?
            .clone();
        retired = receipt["retired_components"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        corrections = receipt["correction_proofs"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let old_retired = retired
            .iter()
            .filter_map(|r| r["component_id"].as_str().map(str::to_owned))
            .collect::<BTreeSet<_>>();
        let mut replacement_by_id = BTreeMap::<String, Value>::new();
        for st in &req.stages {
            let draft = read(&st.component_draft_path, &st.component_draft_sha256)?;
            if let Some(rows) = draft["wall_replacement_lineage"].as_array() {
                if draft["prior_progressive_receipt_sha256"] != prior.receipt_sha256
                    || draft["prior_native_checkpoint_sha256"] != pin
                    || draft["native_geometry_written"] != true
                {
                    return Err(bad("wall replacement prior pin differs"));
                }
                for r in rows {
                    let id = r["old_component_id"]
                        .as_str()
                        .ok_or_else(|| bad("wall replacement logical ID"))?
                        .to_owned();
                    if replacement_by_id.insert(id, r.clone()).is_some() {
                        return Err(bad("duplicate wall replacement logical ID"));
                    }
                }
            }
        }
        let mut remove_roots = BTreeSet::<String>::new();
        let mut new_retired = BTreeSet::new();
        for stage in &stage_rows {
            let f = PathBuf::from(
                stage["component_draft_path"]
                    .as_str()
                    .ok_or_else(|| bad("prior stage path"))?,
            );
            let pin = stage["component_draft_sha256"]
                .as_str()
                .ok_or_else(|| bad("prior stage pin"))?;
            let mut d = read(&f, pin)?;
            let old_cp = read_checkpoint(
                Path::new(
                    stage["checkpoint_path"]
                        .as_str()
                        .ok_or_else(|| bad("prior source checkpoint path"))?,
                ),
                stage["checkpoint_sha256"]
                    .as_str()
                    .ok_or_else(|| bad("prior source checkpoint pin"))?,
            )?;
            let original_bindings = bindings(&d, &old_cp)?;
            if stage["occurrence_bindings"] != json!(original_bindings) {
                return Err(bad("prior source stage mapping differs"));
            }
            let rows = d["accepted_component_candidates"]
                .as_array_mut()
                .ok_or_else(|| bad("prior source components"))?;
            rows.retain(|r| !old_retired.contains(r["component_id"].as_str().unwrap_or("")));
            let live_before = bindings(&d, &before)?;
            let mut requested_replacements: BTreeSet<_> =
                replacement_by_id.keys().cloned().collect();
            if let Some(v) = &selected_replacement {
                requested_replacements.insert(
                    v["old_component_id"]
                        .as_str()
                        .ok_or_else(|| bad("approved old logical ID"))?
                        .to_owned(),
                );
            }
            if req.retire_source_annotation_slabs || !requested_replacements.is_empty() {
                for r in d["accepted_component_candidates"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|r| {
                        (req.retire_source_annotation_slabs && annotation_slab(r))
                            || requested_replacements
                                .contains(r["component_id"].as_str().unwrap_or(""))
                    })
                {
                    let id = r["component_id"]
                        .as_str()
                        .ok_or_else(|| bad("retiring logical source ID"))?;
                    let evidence = if selected_replacement
                        .as_ref()
                        .is_some_and(|v| v["old_component_id"] == id)
                    {
                        let v = selected_replacement.take().unwrap();
                        if v["old_native_occurrences"] != r["native_occurrences"] {
                            return Err(bad("approved old occurrence changed"));
                        }
                        json!({"basis":"owner_confirmed_source_replacement","source_review":v,"actual_source_segment_references":r["source_segment_references"]})
                    } else if let Some(lineage) = replacement_by_id.remove(id) {
                        if r["class"] != "wall"
                            || lineage["original_native_occurrences"] != r["native_occurrences"]
                        {
                            return Err(bad("wall replacement original native identity differs"));
                        }
                        let old = r["actual_material_boxes_mm"]
                            .as_array()
                            .ok_or_else(|| bad("wall replacement source cells"))?;
                        let mut used = BTreeSet::new();
                        for cell in lineage["host_original_cells"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .chain(
                                lineage["retained_remainders"]
                                    .as_array()
                                    .into_iter()
                                    .flatten(),
                            )
                        {
                            let i = cell["original_box_index"]
                                .as_u64()
                                .ok_or_else(|| bad("wall replacement cell index"))?
                                as usize;
                            if old.get(i) != Some(&cell["box_mm"]) || !used.insert(i) {
                                return Err(bad(
                                    "wall replacement lost or duplicated old material",
                                ));
                            }
                        }
                        if used.len() != old.len() {
                            return Err(bad("wall replacement lost material cells"));
                        }
                        json!({"basis":"source_bound_wall_host_repartition","wall_replacement_lineage":lineage,"actual_source_segment_references":r["source_segment_references"]})
                    } else {
                        json!({"basis":"explicit_source_slab_thickness_annotation_layer_not_physical_floor_boundary","actual_source_segment_references":r["source_segment_references"],"previous_geometry_basis":r["geometry_basis"]})
                    };
                    let selected = live_before
                        .iter()
                        .filter(|o| o["component_id"] == id)
                        .cloned()
                        .collect::<Vec<_>>();
                    let roots = selected
                        .iter()
                        .map(|o| o["actual_instance_path"][0].as_str().unwrap().to_owned())
                        .collect::<BTreeSet<_>>();
                    if roots.is_empty() {
                        return Err(bad("selected annotation slab native roots absent"));
                    }
                    for root in &roots {
                        if live_before.iter().any(|o| {
                            o["actual_instance_path"][0] == *root && o["component_id"] != id
                        }) {
                            return Err(bad(
                                "annotation root shared with retained logical component",
                            ));
                        }
                    }
                    remove_roots.extend(roots.iter().cloned());
                    new_retired.insert(id.to_owned());
                    retired.push(json!({"stage_id":stage["stage_id"],"component_id":id,"original_occurrence_bindings":selected,"actual_removed_root_ids":roots,"source_reclassification_evidence":evidence}));
                }
            }
            d["accepted_component_candidates"]
                .as_array_mut()
                .unwrap()
                .retain(|r| !new_retired.contains(r["component_id"].as_str().unwrap_or("")));
            let preserved = bindings(&d, &before)?;
            for c in d["accepted_component_candidates"]
                .as_array()
                .into_iter()
                .flatten()
            {
                if !logical.insert(
                    c["component_id"]
                        .as_str()
                        .ok_or_else(|| bad("prior logical component"))?
                        .to_owned(),
                ) {
                    return Err(bad("duplicate live prior logical ID"));
                }
            }
            original.push((d, preserved));
        }
        if selected_replacement.is_some() {
            return Err(bad("approved replacement old logical ID not live"));
        }
        if !replacement_by_id.is_empty() {
            return Err(bad("wall replacement source logical ID not live"));
        }
        if !remove_roots.is_empty() {
            let dir = req.out.join("source-reclassification");
            fs::create_dir(&dir).map_err(|_| bad("source correction output"))?;
            let cmds = dir.join("remove-annotation-roots.json");
            let output = dir.join("corrected.checkpoint.json");
            fs::write(&cmds,serde_json::to_vec(&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":revision_before,"commands":[{"type":"document_edit","edit":{"kind":"remove","edit":remove_roots}}]})).unwrap()).map_err(|_|bad("actual source reclassification command"))?;
            let result = std::process::Command::new(&req.native)
                .args(["kernel", "apply", "--commands"])
                .arg(&cmds)
                .arg("--checkpoint-in")
                .arg(&path)
                .arg("--checkpoint-out")
                .arg(&output)
                .output()
                .map_err(|_| bad("native source correction carrier"))?;
            let receipt_path = dir.join("correction.stdout.json");
            fs::write(&receipt_path, &result.stdout)
                .map_err(|_| bad("actual correction receipt"))?;
            fs::write(dir.join("correction.stderr.txt"), &result.stderr)
                .map_err(|_| bad("actual correction log"))?;
            if !result.status.success() {
                return Err(bad(
                    "native source correction failed; original source retained",
                ));
            }
            let actual: Value = serde_json::from_slice(&result.stdout)
                .map_err(|_| bad("native source correction receipt JSON"))?;
            let corrected_pin = digest_file(
                &output,
                crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
            )?;
            let after = read_checkpoint(&output, &corrected_pin)?;
            let mut expected = graph(&before)?.clone();
            expected["instances"]
                .as_array_mut()
                .unwrap()
                .retain(|r| !remove_roots.contains(r["id"].as_str().unwrap_or("")));
            for g in expected["groups"].as_array_mut().unwrap() {
                g["members"]
                    .as_array_mut()
                    .unwrap()
                    .retain(|r| !remove_roots.contains(r.as_str().unwrap_or("")));
            }
            if actual["ok"] != true
                || revision(&after)? != revision_before + 1
                || graph(&after)? != &expected
                || after["current"] != before["current"]
                || after["snapshots"] != before["snapshots"]
                || after["edits"]
                    .as_array()
                    .and_then(|r| r.get(..before["edits"].as_array().unwrap().len()))
                    != before["edits"].as_array().map(Vec::as_slice)
            {
                return Err(bad(
                    "native correction changed nonselected source geometry or history",
                ));
            }
            for (d, b) in &original {
                if bindings(d, &after)? != *b {
                    return Err(bad("source correction changed retained logical occurrence"));
                }
            }
            if digest_file(
                &path,
                crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
            )? != pin
            {
                return Err(bad("original cumulative checkpoint changed"));
            }
            corrections.push(json!({"before_checkpoint_sha256":pin,"after_checkpoint_sha256":corrected_pin,"after_checkpoint_path":output,"receipt_path":receipt_path,"receipt_sha256":digest_file(&receipt_path,65536)?,"command_batch_path":cmds,"command_batch_sha256":digest_file(&cmds,1024*1024)?,"actual_prior_nonselected_geometry_verified":true,"actual_removed_root_ids":remove_roots,"native_revision":revision_before+1}));
            current = Some((output, corrected_pin, after));
        } else {
            current = Some((path, pin, before));
        }
    }
    for (i, s) in req.stages.iter().enumerate() {
        let d = read(&s.component_draft_path, &s.component_draft_sha256)?;
        let source = read_checkpoint(&s.checkpoint_path, &s.checkpoint_sha256)?;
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
            let pin = digest_file(
                &output,
                crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
            )?;
            let after = read_checkpoint(&output, &pin)?;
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
        if digest_file(
            &s.checkpoint_path,
            crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
        )? != s.checkpoint_sha256
            || digest_file(&s.component_draft_path, 128 * 1024 * 1024)? != s.component_draft_sha256
        {
            return Err(bad("original source stage changed"));
        }
    }
    let (path, pin, cp) = current.unwrap();
    let count = original.iter().map(|(_, b)| b.len()).sum::<usize>();
    let v = json!({"schema":"tomoai.dxf-progressive-component-draft/1","stages":stage_rows,"append_receipts":append_rows,"retired_components":retired,"correction_proofs":corrections,"native_checkpoint_path":path,"native_checkpoint_sha256":pin,"native_revision":revision(&cp)?,"native_graph_verified":true,"actual_native_occurrence_count":count,"logical_component_count":logical.len(),"source_stages_unchanged":true,"provider_calls":0,"physical_registration_verified":false,"measurement_verified":false});
    fs::write(
        req.out.join("progressive-component-draft.json"),
        serde_json::to_vec(&v).map_err(|_| bad("progressive source receipt encoding"))?,
    )
    .map_err(|_| bad("progressive source receipt write"))?;
    Ok(v)
}
