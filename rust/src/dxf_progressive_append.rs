//! Pinned source-stage native accumulation; no checkpoint rekey or geometry replay.
use crate::{
    reference_runner::{
        digest_file,
        native_checkpoint_context::{
            inspect_context, require_compact_transition_carrier, supports_native_append_batch,
            PriorHistory,
        },
        progressive_floor::{
            append_native_checkpoint_with_codec, verify_append, verify_append_graph_union,
        },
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
    #[serde(default)]
    checkpoint_schema: Option<String>,
    #[serde(default)]
    persist_append_series: bool,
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
    if cp["schema"] == "tomo.native-checkpoint-context/1" {
        if cp["redo_depth"] != 0 || cp["undo_depth"].as_u64().is_none() {
            return Err(bad("native stage must identify current history head"));
        }
        return Ok(rev);
    }
    if cp["cursor"].as_u64() != cp["edits"].as_array().map(|a| a.len() as u64) {
        return Err(bad("native stage must identify current history head"));
    }
    Ok(rev)
}
fn graph(cp: &Value) -> Result<&Value> {
    if cp["schema"] == "tomo.native-checkpoint-context/1" {
        return cp
            .get("document_graph")
            .filter(|v| v.is_object())
            .ok_or_else(|| bad("actual native stage graph unavailable"));
    }
    cp["edits"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .find_map(|e| e.get("document").filter(|d| d.is_object()))
        .ok_or_else(|| bad("actual native stage graph unavailable"))
}
fn active_context(cp: &Value) -> Result<BTreeMap<String, Value>> {
    let mut out = BTreeMap::new();
    for row in cp["active_entities"]
        .as_array()
        .ok_or_else(|| bad("native current entities"))?
    {
        let id = row["entity_id"]
            .as_str()
            .ok_or_else(|| bad("native active entity ID"))?;
        if out.insert(id.to_owned(), row["entity"].clone()).is_some() {
            return Err(bad("duplicate native active entity"));
        }
    }
    Ok(out)
}
fn verify_context_append(old: &Value, source: &Value, after: &Value) -> Result<()> {
    let mut union = active_context(old)?;
    for (id, body) in active_context(source)? {
        if union.insert(id, body).is_some() {
            return Err(bad("independent native active IDs collide"));
        }
    }
    if active_context(after)? != union {
        return Err(bad(
            "native compact append changed protected active entities",
        ));
    }
    verify_append_graph_union(graph(old)?, graph(source)?, graph(after)?, &BTreeSet::new())
}
fn verify_context_series(old: &Value, sources: &[(Stage, Value)], after: &Value) -> Result<()> {
    let mut expected = graph(old)?.clone();
    let mut active = active_context(old)?;
    for (_, source) in sources {
        let next = graph(source)?;
        for key in ["unit_system", "metres_per_unit", "source_omissions"] {
            if expected[key] != next[key] {
                return Err(bad("native append series graph context differs"));
            }
        }
        for key in [
            "layers",
            "materials",
            "groups",
            "definitions",
            "objects",
            "instances",
        ] {
            let mut known: BTreeMap<String, Value> = expected[key]
                .as_array()
                .ok_or_else(|| bad("native graph rows"))?
                .iter()
                .map(|r| {
                    Ok((
                        r["id"]
                            .as_str()
                            .ok_or_else(|| bad("native graph row identity"))?
                            .to_owned(),
                        r.clone(),
                    ))
                })
                .collect::<Result<_>>()?;
            for r in next[key]
                .as_array()
                .ok_or_else(|| bad("native source graph rows"))?
            {
                let id = r["id"]
                    .as_str()
                    .ok_or_else(|| bad("native source graph identity"))?;
                if let Some(previous) = known.get(id) {
                    if !matches!(key, "layers" | "materials") || previous != r {
                        return Err(bad("native append series graph identity collision"));
                    }
                } else {
                    known.insert(id.to_owned(), r.clone());
                }
            }
            expected[key] = json!(known.into_values().collect::<Vec<_>>());
        }
        for (id, body) in active_context(source)? {
            if active.insert(id, body).is_some() {
                return Err(bad("native append series active identity collision"));
            }
        }
    }
    if active_context(after)? != active {
        return Err(bad(
            "native append series changed protected active entities",
        ));
    }
    for key in ["unit_system", "metres_per_unit", "source_omissions"] {
        if expected[key] != graph(after)?[key] {
            return Err(bad("native append series graph context changed"));
        }
    }
    for key in [
        "layers",
        "materials",
        "groups",
        "definitions",
        "objects",
        "instances",
    ] {
        let rows = graph(after)?[key]
            .as_array()
            .ok_or_else(|| bad("native series output graph rows"))?;
        let mut sorted = rows.clone();
        sorted.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
        if expected[key] != json!(sorted) {
            return Err(bad("native append series graph union differs"));
        }
    }
    Ok(())
}
fn append_series(
    req: &Request,
    old_path: &Path,
    old_pin: &str,
    old: &Value,
    sources: &[(Stage, Value)],
    dir: &Path,
) -> Result<(PathBuf, String, Value, Value)> {
    fs::create_dir(dir).map_err(|_| bad("fresh append series directory"))?;
    let manifest = dir.join("append-manifest.json");
    let output = dir.join("accumulated.checkpoint.json");
    let expected = revision(old)?;
    let source_rows = sources
        .iter()
        .map(|(s, _)| json!({"path":s.checkpoint_path,"sha256":s.checkpoint_sha256}))
        .collect::<Vec<_>>();
    fs::write(
        &manifest,
        serde_json::to_vec(
            &json!({"schema":"tomo.cli.document-append-batch/1","sources":source_rows}),
        )
        .unwrap(),
    )
    .map_err(|_| bad("native append series manifest"))?;
    let native = std::process::Command::new(&req.native)
        .args(["kernel", "append-document-batch"])
        .arg(old_path)
        .arg("--manifest")
        .arg(&manifest)
        .arg("--expect-revision")
        .arg(expected.to_string())
        .arg("--expect-target-sha256")
        .arg(old_pin)
        .arg("--checkpoint-out")
        .arg(&output)
        .output()
        .map_err(|_| bad("native append series unavailable"))?;
    let receipt_path = dir.join("append.stdout.json");
    fs::write(&receipt_path, &native.stdout).map_err(|_| bad("native append series receipt"))?;
    fs::write(dir.join("append.stderr.txt"), &native.stderr)
        .map_err(|_| bad("native append series log"))?;
    if !native.status.success() {
        return Err(bad(
            "native append series failure; prior retained, no replay",
        ));
    }
    let receipt: Value = serde_json::from_slice(&native.stdout)
        .map_err(|_| bad("native append series receipt JSON"))?;
    let pin = digest_file(
        &output,
        crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
    )?;
    let count = sources.len() as u64;
    if receipt["schema"] != "tomo.cli.document-append-batch-receipt/1"
        || receipt["ok"] != true
        || receipt["target_sha256"] != old_pin
        || receipt["checkpoint_sha256"] != pin
        || receipt["base_revision"] != expected
        || receipt["revision"] != expected + count
        || receipt["redo_depth"] != 0
    {
        return Err(bad("native append series receipt identity differs"));
    }
    let edits = receipt["batches"]
        .as_array()
        .filter(|r| r.len() == sources.len())
        .ok_or_else(|| bad("native append series edit count"))?;
    for (i, ((s, context), row)) in sources.iter().zip(edits).enumerate() {
        if row["source_sha256"] != s.checkpoint_sha256
            || row["source_revision"] != revision(context)?
            || row["base_revision"] != expected + i as u64
            || row["revision"] != expected + i as u64 + 1
            || row["redo_depth"] != 0
            || row["undo_depth"].as_u64()
                != old["undo_depth"]
                    .as_u64()
                    .and_then(|d| d.checked_add(i as u64 + 1))
        {
            return Err(bad("native append series ordered edit identity differs"));
        }
    }
    let projection = dir.join("native-history-transition.json");
    let after = inspect_context(
        &req.native,
        &req.native_sha256,
        &output,
        &pin,
        expected + count,
        Some("tomo.session-history/7"),
        &projection,
        Some(PriorHistory {
            path: old_path,
            pin: old_pin,
            context: old,
            added_edits: count,
        }),
    )?;
    verify_context_series(old, sources, &after)?;
    let mut proof = json!({"path":receipt_path,"sha256":digest_file(&receipt_path,65536)?,
        "source_checkpoint_sha256s":sources.iter().map(|(s,_)|&s.checkpoint_sha256).collect::<Vec<_>>(),
        "target_before_sha256":old_pin,"successor_checkpoint_sha256":pin,"successor_checkpoint_path":output,
        "actual_prior_graph_and_history_preserved":true,"native_revision":expected+count});
    record_transition(&mut proof, &projection, true)?;
    Ok((output, pin, after, proof))
}
fn draft_revision(d: &Value) -> Result<u64> {
    d["native_result"]["native_document"]["native_revision"]
        .as_u64()
        .ok_or_else(|| bad("actual source native revision absent"))
}
fn inspect_input(
    req: &Request,
    path: &Path,
    pin: &str,
    expected: Option<u64>,
    leaf: &Path,
    compact: bool,
) -> Result<Value> {
    if compact {
        inspect_context(
            &req.native,
            &req.native_sha256,
            path,
            pin,
            expected.ok_or_else(|| bad("native source scope revision absent"))?,
            None,
            leaf,
            None,
        )
    } else {
        read_checkpoint(path, pin)
    }
}
fn transition(
    req: &Request,
    before_path: &Path,
    before_pin: &str,
    before: &Value,
    after_path: &Path,
    after_pin: &str,
    projection: &Path,
    compact: bool,
) -> Result<Value> {
    if compact {
        inspect_context(
            &req.native,
            &req.native_sha256,
            after_path,
            after_pin,
            revision(before)? + 1,
            Some("tomo.session-history/7"),
            projection,
            Some(PriorHistory {
                path: before_path,
                pin: before_pin,
                context: before,
                added_edits: 1,
            }),
        )
    } else {
        read_checkpoint(after_path, after_pin)
    }
}
fn record_transition(row: &mut Value, projection: &Path, compact: bool) -> Result<()> {
    if compact {
        row["native_history_transition_context_path"] = json!(projection);
        row["native_history_transition_context_sha256"] = json!(digest_file(
            projection,
            crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64
        )?);
    }
    Ok(())
}
struct NativeBindingIndex<'a> {
    instances: BTreeMap<&'a str, &'a Value>,
    definitions: BTreeMap<&'a str, &'a Value>,
    objects: BTreeMap<&'a str, &'a Value>,
    body_ids: BTreeMap<&'a str, String>,
}
impl<'a> NativeBindingIndex<'a> {
    fn new(cp: &'a Value) -> Result<Self> {
        let graph = graph(cp)?;
        let rows = |key: &str| -> Result<BTreeMap<&'a str, &'a Value>> {
            graph[key]
                .as_array()
                .ok_or_else(|| bad("native stage graph rows"))?
                .iter()
                .map(|r| {
                    Ok((
                        r["id"]
                            .as_str()
                            .ok_or_else(|| bad("native stage graph identity"))?,
                        r,
                    ))
                })
                .collect()
        };
        Ok(Self {
            instances: rows("instances")?,
            definitions: rows("definitions")?,
            objects: rows("objects")?,
            body_ids: BTreeMap::new(),
        })
    }
    fn row(map: &BTreeMap<&str, &'a Value>, id: &Value) -> Result<&'a Value> {
        map.get(
            id.as_str()
                .ok_or_else(|| bad("native stage occurrence ID"))?,
        )
        .copied()
        .ok_or_else(|| bad("native stage occurrence identity absent"))
    }
    fn body_id(&mut self, obj: &'a Value) -> Result<&str> {
        let id = obj["id"]
            .as_str()
            .ok_or_else(|| bad("actual stage body object identity"))?;
        if !self.body_ids.contains_key(id) {
            let entity = &obj["geometry"]["entity"];
            let archive: Value = serde_json::from_str(
                entity["archive"]
                    .as_str()
                    .ok_or_else(|| bad("actual source stage body archive"))?,
            )
            .map_err(|_| bad("actual body archive JSON"))?;
            if entity["kind"] != "body" || archive["schema"] != "tomo.brep/2" {
                return Err(bad("actual stage body identity or duplicate occurrence"));
            }
            self.body_ids.insert(
                id,
                archive["id"]
                    .as_str()
                    .ok_or_else(|| bad("actual body archive identity"))?
                    .to_owned(),
            );
        }
        Ok(&self.body_ids[id])
    }
}
fn bindings(draft: &Value, cp: &Value) -> Result<Vec<Value>> {
    bindings_indexed(draft, &mut NativeBindingIndex::new(cp)?)
}
fn bindings_indexed(draft: &Value, index: &mut NativeBindingIndex<'_>) -> Result<Vec<Value>> {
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
            let inst = NativeBindingIndex::row(&index.instances, &path[0])?;
            let def = NativeBindingIndex::row(&index.definitions, &o["definition_id"])?;
            let obj = NativeBindingIndex::row(&index.objects, &o["object_id"])?;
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
            if o["source_body_id"].as_str() != Some(index.body_id(obj)?)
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
    run_append_request_impl(raw, false).map(|(value, _)| value)
}
pub(crate) fn run_append_request_published(raw: &[u8]) -> Result<(Value, String)> {
    run_append_request_impl(raw, true)
        .map(|(value, pin)| (value, pin.expect("published append pin")))
}
fn run_append_request_impl(raw: &[u8], pin_requested: bool) -> Result<(Value, Option<String>)> {
    run_append_impl(raw, None, pin_requested)
}
fn run_append(raw: &[u8], approved: Option<&Value>) -> Result<Value> {
    run_append_impl(raw, approved, false).map(|(value, _)| value)
}
fn run_append_impl(
    raw: &[u8],
    approved: Option<&Value>,
    pin_requested: bool,
) -> Result<(Value, Option<String>)> {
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
    let compact = match req.checkpoint_schema.as_deref() {
        None | Some("legacy") => false,
        Some("compact") => true,
        _ => return Err(bad("unknown native checkpoint codec")),
    };
    if compact {
        require_compact_transition_carrier(&req.native, &req.native_sha256)?;
    }
    if req.persist_append_series
        && (!compact || !supports_native_append_batch(&req.native, &req.native_sha256)?)
    {
        return Err(bad(
            "explicit native compact append series carrier required",
        ));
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
        let before = inspect_input(
            &req,
            &path,
            &pin,
            receipt["native_revision"].as_u64(),
            &req.out.join("prior-native-context.json"),
            compact,
        )?;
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
        let mut before_index = NativeBindingIndex::new(&before)?;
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
            let live_before = bindings_indexed(&d, &mut before_index)?;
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
            let preserved = bindings_indexed(&d, &mut before_index)?;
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
            let mut command = std::process::Command::new(&req.native);
            command
                .args(["kernel", "apply", "--commands"])
                .arg(&cmds)
                .arg("--checkpoint-in")
                .arg(&path)
                .arg("--checkpoint-out")
                .arg(&output);
            if compact {
                command.args(["--checkpoint-schema", "compact"]);
            }
            let result = command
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
            let projection = dir.join("native-history-transition.json");
            let after = transition(
                &req,
                &path,
                &pin,
                &before,
                &output,
                &corrected_pin,
                &projection,
                compact,
            )?;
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
            let preserved_history = if compact {
                active_context(&after)? == active_context(&before)?
            } else {
                after["current"] == before["current"]
                    && after["snapshots"] == before["snapshots"]
                    && after["edits"]
                        .as_array()
                        .and_then(|r| r.get(..before["edits"].as_array().unwrap().len()))
                        == before["edits"].as_array().map(Vec::as_slice)
            };
            if actual["ok"] != true
                || revision(&after)? != revision_before + 1
                || graph(&after)? != &expected
                || !preserved_history
            {
                return Err(bad(
                    "native correction changed nonselected source geometry or history",
                ));
            }
            let mut after_index = NativeBindingIndex::new(&after)?;
            for (d, b) in &original {
                if bindings_indexed(d, &mut after_index)? != *b {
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
            let mut correction = json!({"before_checkpoint_sha256":pin,"after_checkpoint_sha256":corrected_pin,"after_checkpoint_path":output,"receipt_path":receipt_path,"receipt_sha256":digest_file(&receipt_path,65536)?,"command_batch_path":cmds,"command_batch_sha256":digest_file(&cmds,1024*1024)?,"actual_prior_nonselected_geometry_verified":true,"actual_removed_root_ids":remove_roots,"native_revision":revision_before+1});
            record_transition(&mut correction, &projection, compact)?;
            corrections.push(correction);
            current = Some((output, corrected_pin, after));
        } else {
            current = Some((path, pin, before));
        }
    }
    let mut pending_series = Vec::<(Stage, Value)>::new();
    for (i, s) in req.stages.iter().enumerate() {
        let d = read(&s.component_draft_path, &s.component_draft_sha256)?;
        let expected_source = if compact {
            Some(draft_revision(&d)?)
        } else {
            None
        };
        let source = inspect_input(
            &req,
            &s.checkpoint_path,
            &s.checkpoint_sha256,
            expected_source,
            &req.out
                .join(format!("source-native-context-{:03}.json", i + 1)),
            compact,
        )?;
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
        if req.persist_append_series && current.is_some() {
            pending_series.push((s.clone(), source));
            stage_rows.push(json!({"stage_id":stage_id,"component_draft_path":s.component_draft_path,"component_draft_sha256":s.component_draft_sha256,"checkpoint_path":s.checkpoint_path,"checkpoint_sha256":s.checkpoint_sha256,"source_collection_sha256":d["source_collection_sha256"],"occurrence_bindings":before_bindings}));
            original.push((d, before_bindings));
            continue;
        }
        if let Some((old_path, old_sha, old_cp)) = current.take() {
            let dir = req.out.join(format!("append-{:03}", i + 1));
            fs::create_dir(&dir).map_err(|_| bad("fresh native append evidence directory"))?;
            let output = dir.join("accumulated.checkpoint.json");
            let expected = revision(&old_cp)?;
            let native_receipt = append_native_checkpoint_with_codec(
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
                compact,
            )?;
            let pin = digest_file(
                &output,
                crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
            )?;
            let projection = dir.join("native-history-transition.json");
            let after = transition(
                &req,
                &old_path,
                &old_sha,
                &old_cp,
                &output,
                &pin,
                &projection,
                compact,
            )?;
            if compact {
                verify_context_append(&old_cp, &source, &after)?;
            } else {
                verify_append(&old_cp, &source, &after, &BTreeSet::new())?;
            }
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
            let mut append_proof = json!({"path":receipt_path,"sha256":digest_file(&receipt_path,65536)?,"source_checkpoint_sha256":s.checkpoint_sha256,"target_before_sha256":old_sha,"successor_checkpoint_sha256":pin,"successor_checkpoint_path":output,"actual_prior_graph_and_history_preserved":true,"native_revision":expected+1});
            record_transition(&mut append_proof, &projection, compact)?;
            append_rows.push(append_proof);
            current = Some((output, pin, after));
        } else {
            current = Some((
                s.checkpoint_path.clone(),
                s.checkpoint_sha256.clone(),
                source,
            ));
        }
        let after = &current.as_ref().unwrap().2;
        let mut after_index = NativeBindingIndex::new(after)?;
        if bindings_indexed(&d, &mut after_index)? != before_bindings {
            return Err(bad("source stage occurrence mapping not preserved"));
        }
        for (prior, old_bindings) in &original {
            if bindings_indexed(prior, &mut after_index)? != *old_bindings {
                return Err(bad("prior source stage occurrence mapping changed"));
            }
        }
        stage_rows.push(json!({"stage_id":stage_id,"component_draft_path":s.component_draft_path,"component_draft_sha256":s.component_draft_sha256,"checkpoint_path":s.checkpoint_path,"checkpoint_sha256":s.checkpoint_sha256,"source_collection_sha256":d["source_collection_sha256"],"occurrence_bindings":before_bindings}));
        original.push((d, before_bindings));
    }
    if !pending_series.is_empty() {
        let (old_path, old_sha, old_cp) = current
            .take()
            .ok_or_else(|| bad("native append series prior"))?;
        let (path, pin, after, proof) = append_series(
            &req,
            &old_path,
            &old_sha,
            &old_cp,
            &pending_series,
            &req.out.join("append-series"),
        )?;
        let mut index = NativeBindingIndex::new(&after)?;
        for (d, b) in &original {
            if bindings_indexed(d, &mut index)? != *b {
                return Err(bad("native append series occurrence mapping changed"));
            }
        }
        append_rows.push(proof);
        current = Some((path, pin, after));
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
    let mut v = json!({"schema":"tomoai.dxf-progressive-component-draft/1","stages":stage_rows,"append_receipts":append_rows,"retired_components":retired,"correction_proofs":corrections,"native_checkpoint_path":path,"native_checkpoint_sha256":pin,"native_revision":revision(&cp)?,"native_graph_verified":true,"actual_native_occurrence_count":count,"logical_component_count":logical.len(),"source_stages_unchanged":true,"provider_calls":0,"physical_registration_verified":false,"measurement_verified":false});
    if compact {
        v["native_checkpoint_schema"] = cp["checkpoint_schema"].clone();
    }
    let bytes = serde_json::to_vec(&v).map_err(|_| bad("progressive source receipt encoding"))?;
    fs::write(req.out.join("progressive-component-draft.json"), &bytes)
        .map_err(|_| bad("progressive source receipt write"))?;
    let pin = pin_requested.then(|| crate::agent_loop::hash(&bytes));
    Ok((v, pin))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod compact_source_tests {
    use super::*;
    #[test]
    #[ignore = "requires actual retained generic wall stages and a native history-prefix carrier"]
    fn actual_compact_source_correction_append_and_ifc() {
        let env_path = |k| PathBuf::from(std::env::var_os(k).unwrap());
        let root = env_path("TOMOAI_COMPACT_PIPELINE_FIXTURE");
        let native = env_path("TOMOAI_COMPACT_PIPELINE_NATIVE");
        let out = env_path("TOMOAI_COMPACT_PIPELINE_OUT");
        let nh = digest_file(&native, 256 * 1024 * 1024).unwrap();
        fs::create_dir(&out).unwrap();
        let hash = |p: &Path| {
            digest_file(
                p,
                crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
            )
            .unwrap()
        };
        let prior = root.join("prior/progressive-component-draft.json");
        let prior_pin = hash(&prior);
        let base = read(&prior, &prior_pin).unwrap();
        let base_cp = PathBuf::from(base["native_checkpoint_path"].as_str().unwrap());
        let base_pin = hash(&base_cp);
        let stage = |leaf: &str| {
            let d = root.join(leaf).join("component-draft.json");
            let cp = root
                .join(leaf)
                .join("native/document/master.checkpoint.json");
            json!({"component_draft_path":d,"component_draft_sha256":hash(&d),"checkpoint_path":cp,"checkpoint_sha256":hash(&cp)})
        };
        let host = stage("host");
        let next = stage("second");
        let request = |previous: &Path, source: Value, dest: &Path| json!({"schema":"tomoai.dxf-progressive-component-draft-request/1","native":native,"native_sha256":nh,"out":dest,"checkpoint_schema":"compact","prior":{"receipt_path":previous,"receipt_sha256":hash(previous)},"stages":[source]});
        let first_dir = out.join("correction-and-append");
        let first = run_append_request(
            &serde_json::to_vec(&request(&prior, host.clone(), &first_dir)).unwrap(),
        )
        .unwrap();
        assert_eq!(first["native_checkpoint_schema"], "tomo.session-history/7");
        assert_eq!(
            first["native_revision"].as_u64().unwrap(),
            base["native_revision"].as_u64().unwrap() + 2
        );
        assert!(first["retired_components"]
            .as_array()
            .is_some_and(|r| !r.is_empty()));
        let first_receipt = first_dir.join("progressive-component-draft.json");
        let second_dir = out.join("next-source-stage");
        let second = run_append_request(
            &serde_json::to_vec(&request(&first_receipt, next.clone(), &second_dir)).unwrap(),
        )
        .unwrap();
        let rev = second["native_revision"].as_u64().unwrap();
        assert_eq!(rev, first["native_revision"].as_u64().unwrap() + 1);
        assert_eq!(second["native_checkpoint_schema"], "tomo.session-history/7");
        let cp = PathBuf::from(second["native_checkpoint_path"].as_str().unwrap());
        let cp_pin = hash(&cp);
        let second_receipt = second_dir.join("progressive-component-draft.json");
        let prior_ctx_path = first_dir.join("prior-native-context.json");
        let prior_ctx: Value = serde_json::from_slice(&fs::read(&prior_ctx_path).unwrap()).unwrap();
        let first_cp = PathBuf::from(first["native_checkpoint_path"].as_str().unwrap());
        let first_ctx = inspect_context(
            &native,
            &nh,
            &first_cp,
            &hash(&first_cp),
            rev - 1,
            Some("tomo.session-history/7"),
            &out.join("first-context.json"),
            None,
        )
        .unwrap();
        let mut undo_input = first_cp.clone();
        for i in 0..4 {
            let operation = if i < 2 { "undo" } else { "redo" };
            let expected = rev - 1 + i;
            let batch = out.join(format!("{operation}-{i}.batch.json"));
            let output = out.join(format!("{operation}-{i}.checkpoint.json"));
            fs::write(&batch,serde_json::to_vec(&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":expected,"commands":[{"type":operation}]})).unwrap()).unwrap();
            let actual = std::process::Command::new(&native)
                .args(["kernel", "apply", "--commands"])
                .arg(batch)
                .arg("--checkpoint-in")
                .arg(&undo_input)
                .arg("--checkpoint-out")
                .arg(&output)
                .args(["--checkpoint-schema", "compact"])
                .output()
                .unwrap();
            assert!(
                actual.status.success(),
                "{}",
                String::from_utf8_lossy(&actual.stderr)
            );
            let ctx = inspect_context(
                &native,
                &nh,
                &output,
                &hash(&output),
                expected + 1,
                Some("tomo.session-history/7"),
                &out.join(format!("{operation}-{i}.context.json")),
                None,
            )
            .unwrap();
            if i == 1 || i == 3 {
                let want = if i == 1 { &prior_ctx } else { &first_ctx };
                assert_eq!(ctx["document_graph"], want["document_graph"]);
                assert_eq!(ctx["active_entities"], want["active_entities"]);
                assert_eq!(ctx["undo_depth"], want["undo_depth"]);
            }
            undo_input = output;
        }
        let exported = crate::cad2bim_ifc_progressive_mapping::export_cad2bim_ifc_progressive(
            &second_receipt,
            &cp,
            &native,
            &nh,
            &out.join("ifc"),
        )
        .unwrap();
        assert!(exported.ifc.is_file());
        assert_eq!(exported.result["actual_ifc_exported"], true);
        assert!(exported.result["linked_openings"]
            .as_u64()
            .is_some_and(|n| n > 0));
        let exchange = read_checkpoint(
            &exported.exchange_checkpoint,
            &hash(&exported.exchange_checkpoint),
        )
        .unwrap();
        assert_eq!(exchange["schema"], "tomo.session-history/7");
        assert_eq!(hash(&cp), cp_pin);
        assert_eq!(hash(&base_cp), base_pin);
        assert_eq!(hash(&prior), prior_pin);
        println!("actual compact correction + two source appends: rev {rev}, logical {}, occurrences {}, IFC links {}",second["logical_component_count"],second["actual_native_occurrence_count"],exported.result["linked_openings"]);
    }
    #[test]
    #[ignore = "actual retained generic independent source stages and public native append series carrier"]
    fn actual_compact_source_append_series_and_ifc() {
        let env = |k| PathBuf::from(std::env::var_os(k).unwrap());
        let root = env("TOMOAI_COMPACT_PIPELINE_FIXTURE");
        let native = env("TOMOAI_COMPACT_PIPELINE_NATIVE");
        let out = env("TOMOAI_COMPACT_PIPELINE_OUT");
        let nh = digest_file(&native, 256 * 1024 * 1024).unwrap();
        fs::create_dir(&out).unwrap();
        let hash = |p: &Path| {
            digest_file(
                p,
                crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES as u64,
            )
            .unwrap()
        };
        let prior = root.join("prior/progressive-component-draft.json");
        let prior_pin = hash(&prior);
        let base = read(&prior, &prior_pin).unwrap();
        let stage = |leaf: &str| {
            let d = root.join(leaf).join("component-draft.json");
            let cp = root
                .join(leaf)
                .join("native/document/master.checkpoint.json");
            json!({"component_draft_path":d,"component_draft_sha256":hash(&d),"checkpoint_path":cp,"checkpoint_sha256":hash(&cp)})
        };
        let stages = [stage("host"), stage("second")];
        let start = std::time::Instant::now();
        let v=run_append_request(&serde_json::to_vec(&json!({"schema":"tomoai.dxf-progressive-component-draft-request/1","native":native,"native_sha256":nh,
          "out":out.join("append"),"checkpoint_schema":"compact","persist_append_series":true,"prior":{"receipt_path":prior,"receipt_sha256":prior_pin},
          "stages":stages})).unwrap()).unwrap();
        assert_eq!(
            v["native_revision"].as_u64(),
            base["native_revision"].as_u64().map(|n| n + 3)
        );
        assert_eq!(v["native_checkpoint_schema"], "tomo.session-history/7");
        assert_eq!(
            v["append_receipts"].as_array().unwrap().last().unwrap()["source_checkpoint_sha256s"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        let cp = PathBuf::from(v["native_checkpoint_path"].as_str().unwrap());
        let expected = env("TOMOAI_COMPACT_PIPELINE_EXPECTED_CP");
        assert_eq!(hash(&cp), hash(&expected));
        let receipt = out.join("append/progressive-component-draft.json");
        let ifc = crate::cad2bim_ifc_progressive_mapping::export_cad2bim_ifc_progressive(
            &receipt,
            &cp,
            &native,
            &nh,
            &out.join("ifc"),
        )
        .unwrap();
        assert_eq!(ifc.result["actual_ifc_exported"], true);
        assert!(ifc.result["linked_openings"]
            .as_u64()
            .is_some_and(|n| n > 0));
        assert_eq!(hash(&prior), prior_pin);
        println!("actual source append series elapsed {:?}, native rev {}, actual native {} and IFC links {}",start.elapsed(),v["native_revision"],v["actual_native_occurrence_count"],ifc.result["linked_openings"]);
    }
}
