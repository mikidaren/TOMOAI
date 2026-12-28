//! One complete IFC mapping over an actual ordered native append history.
//! Original stage source identities remain authoritative; no rekeying,
//! geometry edits, guessed layer heights or reference-answer data.
use crate::{
    cad2bim_ifc_mapping::{
        fault, hash_file, prepare_cad2bim_ifc_factorized_mapping, read_json, required,
        Cad2bimIfcMapping,
    },
    cad2bim_ifc_opening_exchange::{export_bound, OpeningIfcExport},
    types::{ErrorCode, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Deserialize, Serialize, PartialEq)]
pub struct ProgressiveOccurrenceBinding {
    pub component_id: String,
    pub source_body_id: String,
    pub source_object_id: String,
    pub source_instance_path: Vec<String>,
    pub actual_body_id: String,
    pub actual_object_id: String,
    pub actual_instance_path: Vec<String>,
    pub identity_verified: bool,
}
#[derive(Debug, Deserialize)]
pub struct ProgressiveSourceStage {
    pub stage_id: String,
    pub component_draft_path: PathBuf,
    pub component_draft_sha256: String,
    pub checkpoint_path: PathBuf,
    pub checkpoint_sha256: String,
    pub source_collection_sha256: String,
    #[serde(default)]
    pub occurrence_bindings: Vec<ProgressiveOccurrenceBinding>,
}
#[derive(Debug, Deserialize)]
pub struct ProgressiveAppendProof {
    #[serde(alias = "receipt_path")]
    pub path: PathBuf,
    #[serde(alias = "receipt_sha256")]
    pub sha256: String,
    pub source_checkpoint_sha256: String,
    pub target_before_sha256: String,
    pub successor_checkpoint_sha256: String,
    pub actual_prior_graph_and_history_preserved: bool,
    #[serde(default)]
    pub successor_checkpoint_path: Option<PathBuf>,
}
#[derive(Debug, Deserialize, Serialize)]
pub struct RetiredLogicalComponent {
    pub component_id: String,
    pub stage_id: String,
    pub original_occurrence_bindings: Vec<ProgressiveOccurrenceBinding>,
    pub source_reclassification_evidence: Value,
    pub actual_removed_root_ids: Vec<String>,
}
#[derive(Debug, Deserialize, Serialize)]
pub struct ProgressiveCorrectionProof {
    pub before_checkpoint_sha256: String,
    pub after_checkpoint_sha256: String,
    pub after_checkpoint_path: PathBuf,
    pub receipt_path: PathBuf,
    pub receipt_sha256: String,
    pub command_batch_path: PathBuf,
    pub command_batch_sha256: String,
    pub actual_prior_nonselected_geometry_verified: bool,
    pub actual_removed_root_ids: Vec<String>,
    pub native_revision: u64,
}
#[derive(Debug, Deserialize)]
pub struct ProgressiveComponentReceipt {
    pub schema: String,
    pub native_checkpoint_sha256: String,
    pub native_revision: u64,
    pub native_graph_verified: bool,
    pub source_stages_unchanged: bool,
    pub actual_native_occurrence_count: usize,
    pub logical_component_count: usize,
    pub stages: Vec<ProgressiveSourceStage>,
    pub append_receipts: Vec<ProgressiveAppendProof>,
    #[serde(default)]
    pub retired_components: Vec<RetiredLogicalComponent>,
    #[serde(default)]
    pub correction_proofs: Vec<ProgressiveCorrectionProof>,
}
fn err(message: impl Into<String>) -> crate::types::Fault {
    fault(ErrorCode::Stale, message)
}
fn rows(v: &Value) -> Result<&Vec<Value>> {
    v.as_array()
        .ok_or_else(|| err("actual progressive rows missing"))
}
fn path(base: &Path, p: &Path) -> Result<PathBuf> {
    fs::canonicalize(if p.is_absolute() {
        p.to_path_buf()
    } else {
        base.join(p)
    })
    .map_err(|e| err(e.to_string()))
}
fn pin(base: &Path, p: &Path, sha: &str) -> Result<PathBuf> {
    let file = path(base, p)?;
    if hash_file(&file)? != sha {
        return Err(err("actual progressive source or receipt digest differs"));
    }
    Ok(file)
}
fn strings(v: &Value) -> Result<Vec<String>> {
    rows(v)?
        .iter()
        .map(|x| {
            x.as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .ok_or_else(|| err("actual occurrence path missing"))
        })
        .collect()
}
type OccurrenceKey = (String, String, Vec<String>);
fn verify_stage_occurrences(
    stage: &ProgressiveSourceStage,
    b: &Cad2bimIfcMapping,
    appended: bool,
) -> Result<()> {
    let source = rows(&b.manifest["source_occurrences"])?;
    if stage.occurrence_bindings.is_empty() && !appended {
        return Ok(());
    }
    let mut actual = BTreeMap::<OccurrenceKey, &ProgressiveOccurrenceBinding>::new();
    for m in &stage.occurrence_bindings {
        // Native append currently explicitly preserves identities and rejects
        // collisions; no unproven caller remap is accepted.
        if !m.identity_verified
            || m.source_body_id != m.actual_body_id
            || m.source_object_id != m.actual_object_id
            || m.source_instance_path != m.actual_instance_path
        {
            return Err(err(
                "actual append changed occurrence identity; native rekey proof required",
            ));
        }
        let key = (
            m.source_body_id.clone(),
            m.source_object_id.clone(),
            m.source_instance_path.clone(),
        );
        if actual.insert(key, m).is_some() {
            return Err(err("duplicate actual stage occurrence binding"));
        }
    }
    let parts = rows(&b.source_binding["components"])?;
    for s in source {
        let key = (
            required(s, "source_body_id")?.to_owned(),
            required(s, "object_id")?.to_owned(),
            strings(&s["instance_path"])?,
        );
        let m = actual
            .remove(&key)
            .ok_or_else(|| err("actual cumulative occurrence binding missing"))?;
        let part = parts
            .iter()
            .find(|x| x["ifc_body_id"] == s["body_id"])
            .ok_or_else(|| err("stage logical source binding missing"))?;
        if part["component_id"] != m.component_id {
            return Err(err(
                "actual stage logical component differs from append proof",
            ));
        }
    }
    if !actual.is_empty() {
        return Err(err("append proof names unknown stage occurrences"));
    }
    Ok(())
}

fn apply_correction_proof(
    dir: &Path,
    c: &ProgressiveCorrectionProof,
    known_retired_roots: &BTreeSet<String>,
    corrected_roots: &mut BTreeSet<String>,
    prior_pin: &mut String,
    prior_revision: &mut u64,
) -> Result<()> {
    let receipt = read_json(&pin(dir, &c.receipt_path, &c.receipt_sha256)?)?;
    let batch = read_json(&pin(dir, &c.command_batch_path, &c.command_batch_sha256)?)?;
    let successor = pin(dir, &c.after_checkpoint_path, &c.after_checkpoint_sha256)?;
    let command = rows(&batch["commands"])?;
    let declared_roots: BTreeSet<_> = c.actual_removed_root_ids.iter().cloned().collect();
    if !c.actual_prior_nonselected_geometry_verified
        || c.before_checkpoint_sha256 != *prior_pin
        || prior_revision.checked_add(1) != Some(c.native_revision)
        || receipt["command"] != "kernel apply"
        || receipt["ok"] != true
        || receipt["base_revision"].as_u64() != Some(*prior_revision)
        || receipt["revision"].as_u64() != Some(c.native_revision)
        || receipt["command_count"] != 1
        || receipt["changed_count"] != 1
        || batch["schema"] != "tomo.cli.kernel-batch/1"
        || batch["expected_revision"].as_u64() != Some(*prior_revision)
        || command.len() != 1
        || command[0]["type"] != "document_edit"
        || command[0]["edit"]["kind"] != "remove"
        || declared_roots.is_empty()
        || !declared_roots.is_subset(known_retired_roots)
        || !declared_roots.is_disjoint(corrected_roots)
        || strings(&command[0]["edit"]["edit"])?
            .into_iter()
            .collect::<BTreeSet<_>>()
            != declared_roots
        || path(dir, Path::new(required(&receipt, "checkpoint_out")?))? != successor
    {
        return Err(err(
            "actual native single removal correction proof differs from retired logical roots",
        ));
    }
    corrected_roots.extend(declared_roots);
    *prior_pin = c.after_checkpoint_sha256.clone();
    *prior_revision = c.native_revision;
    Ok(())
}
pub fn prepare_cad2bim_ifc_progressive_mapping(
    receipt: &Path,
    checkpoint: &Path,
) -> Result<Cad2bimIfcMapping> {
    let r: ProgressiveComponentReceipt = serde_json::from_value(read_json(receipt)?)
        .map_err(|e| err(format!("invalid actual progressive receipt: {e}")))?;
    if r.schema != "tomoai.dxf-progressive-component-draft/1"
        || !r.native_graph_verified
        || !r.source_stages_unchanged
        || r.stages.is_empty()
        || r.append_receipts.len() + 1 != r.stages.len()
        || hash_file(checkpoint)? != r.native_checkpoint_sha256
    {
        return Err(err(
            "expected complete verified actual progressive checkpoint and ordered append chain",
        ));
    }
    let receipt_path = fs::canonicalize(receipt).map_err(|e| err(e.to_string()))?;
    let dir = receipt_path
        .parent()
        .ok_or_else(|| err("progressive receipt parent missing"))?;
    let mut prior_pin = String::new();
    let mut prior_revision = 0;
    let mut project = Value::Null;
    let mut spatial = Vec::<Value>::new();
    let mut occurrences = Vec::new();
    let mut profiles = Vec::new();
    let mut native_occurrences = Vec::new();
    let mut logical = Vec::new();
    let mut bindings = Vec::new();
    let mut stages = Vec::new();
    let mut append_chain = Vec::new();
    let mut opening_rows = Vec::new();
    let mut stage_ids = BTreeSet::new();
    let mut logical_ids = BTreeSet::new();
    let mut exchange_ids = BTreeSet::new();
    let mut physical_registration = true;
    let mut applied_corrections = 0;
    let mut corrected_roots = BTreeSet::new();
    let mut retired_parts = BTreeSet::new();
    let mut retired_components_seen = BTreeSet::new();
    let mut retired_roots = BTreeSet::new();
    if r.retired_components.is_empty() != r.correction_proofs.is_empty() {
        return Err(err(
            "actual native correction and retired logical products must be supplied together",
        ));
    }
    let mut measurement = true;
    for (i, stage) in r.stages.iter().enumerate() {
        if stage.stage_id.is_empty() || !stage_ids.insert(&stage.stage_id) {
            return Err(err("duplicate or empty actual stage identity"));
        }
        let draft = pin(
            dir,
            &stage.component_draft_path,
            &stage.component_draft_sha256,
        )?;
        let cp = pin(dir, &stage.checkpoint_path, &stage.checkpoint_sha256)?;
        let b = prepare_cad2bim_ifc_factorized_mapping(&draft, &cp)?;
        if b.source_binding["source_collection_sha256"] != stage.source_collection_sha256 {
            return Err(err("original stage source collection identity differs"));
        }
        let revision = b.manifest["expected_revision"]
            .as_u64()
            .ok_or_else(|| err("actual stage revision missing"))?;
        verify_stage_occurrences(stage, &b, i > 0)?;
        if i == 0 {
            prior_pin = stage.checkpoint_sha256.clone();
            prior_revision = revision;
        } else {
            while let Some(c) = r.correction_proofs.get(applied_corrections) {
                if c.before_checkpoint_sha256 != prior_pin {
                    break;
                }
                apply_correction_proof(
                    dir,
                    c,
                    &retired_roots,
                    &mut corrected_roots,
                    &mut prior_pin,
                    &mut prior_revision,
                )?;
                applied_corrections += 1;
            }
            let a = &r.append_receipts[i - 1];
            let proof_path = pin(dir, &a.path, &a.sha256)?;
            let proof = read_json(&proof_path)?;
            if !a.actual_prior_graph_and_history_preserved
                || proof["schema"] != "tomo.cli.document-append-receipt/1"
                || proof["ok"] != true
                || a.source_checkpoint_sha256 != stage.checkpoint_sha256
                || a.target_before_sha256 != prior_pin
                || proof["source_sha256"] != a.source_checkpoint_sha256
                || proof["target_sha256"] != a.target_before_sha256
                || proof["checkpoint_sha256"] != a.successor_checkpoint_sha256
                || proof["source_revision"].as_u64() != Some(revision)
                || proof["base_revision"].as_u64() != Some(prior_revision)
                || proof["revision"].as_u64() != prior_revision.checked_add(1)
                || proof["redo_depth"].as_u64() != Some(0)
            {
                return Err(err(
                    "native append receipt does not prove ordered identity-preserving successor",
                ));
            }
            let successor = if let Some(p) = &a.successor_checkpoint_path {
                path(dir, p)?
            } else {
                path(
                    proof_path.parent().unwrap_or(dir),
                    Path::new(required(&proof, "checkpoint_out")?),
                )?
            };
            if hash_file(&successor)? != a.successor_checkpoint_sha256 {
                return Err(err("actual append successor bytes differ"));
            }
            prior_pin = a.successor_checkpoint_sha256.clone();
            prior_revision = proof["revision"].as_u64().unwrap();
            append_chain.push(json!({"stage_id":stage.stage_id,"append_receipt_sha256":a.sha256,"source_checkpoint_sha256":a.source_checkpoint_sha256,"target_before_sha256":a.target_before_sha256,"successor_checkpoint_sha256":a.successor_checkpoint_sha256,"native_revision":prior_revision}));
        }
        for retired in r
            .retired_components
            .iter()
            .filter(|x| x.stage_id == stage.stage_id)
        {
            if !retired_components_seen.insert((&retired.stage_id, &retired.component_id)) {
                return Err(err("duplicate retired logical identity"));
            }
            let mut actual_roots = BTreeSet::new();
            let mut actual_bindings = Vec::new();
            for part in rows(&b.source_binding["components"])?
                .iter()
                .filter(|p| p["component_id"] == retired.component_id)
            {
                let body = required(part, "ifc_body_id")?;
                let src = rows(&b.manifest["source_occurrences"])?
                    .iter()
                    .find(|x| x["body_id"] == body)
                    .ok_or_else(|| err("retired native part missing"))?;
                let instance_path = strings(&src["instance_path"])?;
                actual_roots.insert(
                    instance_path
                        .first()
                        .ok_or_else(|| err("retired component must name actual native root"))?
                        .clone(),
                );
                let body_id = required(src, "source_body_id")?.to_owned();
                let object_id = required(src, "object_id")?.to_owned();
                actual_bindings.push(ProgressiveOccurrenceBinding {
                    component_id: retired.component_id.clone(),
                    source_body_id: body_id.clone(),
                    actual_body_id: body_id,
                    source_object_id: object_id.clone(),
                    actual_object_id: object_id,
                    source_instance_path: instance_path.clone(),
                    actual_instance_path: instance_path,
                    identity_verified: true,
                });
                if !retired_parts.insert(body.to_owned()) {
                    return Err(err("duplicate retired component part"));
                }
            }
            if actual_bindings.is_empty()
                || actual_bindings.len() != retired.original_occurrence_bindings.len()
                || !actual_bindings
                    .iter()
                    .all(|x| retired.original_occurrence_bindings.contains(x))
                || actual_roots != retired.actual_removed_root_ids.iter().cloned().collect()
                || retired.source_reclassification_evidence.is_null()
            {
                return Err(err("retired component does not bind actual original parts/root identities and source evidence"));
            }
            retired_roots.extend(actual_roots);
        }
        let mut storey_ids = BTreeMap::<String, String>::new();
        if i == 0 {
            project = b.manifest["mapping"]["project"].clone();
        }
        for row in rows(&b.manifest["mapping"]["spatial"])? {
            let id = required(row, "id")?;
            if row["kind"] != "storey" {
                if i == 0 {
                    spatial.push(row.clone());
                }
                continue;
            }
            // All stage storeys carry an explicit accepted nominal coordinate.
            // Merge only identical frames, never derive a floor from geometry.
            let same = spatial
                .iter()
                .find(|s| s["kind"] == "storey" && s["world_frame"] == row["world_frame"]);
            let final_id = if let Some(s) = same {
                required(s, "id")?.to_owned()
            } else {
                if spatial
                    .iter()
                    .any(|s| s["id"] == id || s["uuid"] == row["uuid"])
                {
                    return Err(err("different actual storeys have colliding identity"));
                }
                spatial.push(row.clone());
                id.to_owned()
            };
            storey_ids.insert(id.to_owned(), final_id);
        }
        if !rows(&b.manifest["mapping"]["materials"])?.is_empty() {
            return Err(err(
                "progressive material association needs explicit common mapping",
            ));
        }
        for s in rows(&b.manifest["mapping"]["occurrences"])? {
            if !exchange_ids.insert(required(s, "body_id")?.to_owned()) {
                return Err(err("duplicate appended native part identity"));
            }
            let mut row = s.clone();
            row["storey_id"] = json!(storey_ids
                .get(required(s, "storey_id")?)
                .ok_or_else(|| err("stage storey not mapped"))?);
            occurrences.push(row);
        }
        profiles.extend(rows(&b.manifest["profiles"])?.iter().cloned());
        native_occurrences.extend(rows(&b.manifest["source_occurrences"])?.iter().cloned());
        for g in rows(&b.manifest["logical_products"])? {
            if !logical_ids.insert(required(g, "uuid")?.to_owned()) {
                return Err(err(
                    "source logical IFC identity appears in multiple stages",
                ));
            }
            logical.push(g.clone());
        }
        for part in rows(&b.source_binding["components"])? {
            let mut p = part.clone();
            let stage_part = rows(&b.manifest["mapping"]["occurrences"])?
                .iter()
                .find(|x| x["body_id"] == part["ifc_body_id"])
                .ok_or_else(|| err("actual stage part mapping missing"))?;
            p["progressive_stage_id"] = json!(stage.stage_id);
            p["source_stage_collection_sha256"] = json!(stage.source_collection_sha256);
            p["source_stage_checkpoint_sha256"] = json!(stage.checkpoint_sha256);
            p["cumulative_storey_id"] = json!(storey_ids
                .get(required(stage_part, "storey_id")?)
                .ok_or_else(|| err("stage part storey missing"))?);
            bindings.push(p);
        }
        let actual_draft = read_json(&draft)?;
        if let Some(os) = actual_draft["accepted_opening_bindings"].as_array() {
            opening_rows.extend(os.iter().cloned());
        }
        physical_registration &= b.source_binding["physical_registration_verified"] == true;
        measurement &= b.source_binding["measurement_verified"] == true;
        stages.push(json!({"stage_id":stage.stage_id,"component_draft_sha256":stage.component_draft_sha256,"source_collection_sha256":stage.source_collection_sha256,"stage_checkpoint_sha256":stage.checkpoint_sha256,"stage_revision":revision,"actual_occurrence_count":rows(&b.manifest["source_occurrences"])?.len(),"logical_product_count":rows(&b.manifest["logical_products"])?.len(),"identity_preserved_in_append":true}));
    }
    if !r.correction_proofs.is_empty() {
        while let Some(c) = r.correction_proofs.get(applied_corrections) {
            if c.before_checkpoint_sha256 != prior_pin {
                break;
            }
            apply_correction_proof(
                dir,
                c,
                &retired_roots,
                &mut corrected_roots,
                &mut prior_pin,
                &mut prior_revision,
            )?;
            applied_corrections += 1;
        }
        if applied_corrections != r.correction_proofs.len()
            || corrected_roots != retired_roots
            || retired_parts.is_empty()
            || retired_components_seen.len() != r.retired_components.len()
        {
            return Err(err("actual correction not bound to ordered native chain"));
        }
        for row in &native_occurrences {
            if strings(&row["instance_path"])?
                .first()
                .is_some_and(|root| retired_roots.contains(root))
                && !retired_parts.contains(required(row, "body_id")?)
            {
                return Err(err(
                    "retired native root also contains a retained logical product",
                ));
            }
        }
        let live = |row: &Value| {
            !row["body_id"]
                .as_str()
                .is_some_and(|id| retired_parts.contains(id))
        };
        occurrences.retain(live);
        profiles.retain(live);
        native_occurrences.retain(live);
        bindings.retain(|row| {
            !row["ifc_body_id"]
                .as_str()
                .is_some_and(|id| retired_parts.contains(id))
        });
        logical.retain(|row| {
            !row["body_ids"].as_array().is_some_and(|ids| {
                ids.iter()
                    .all(|id| id.as_str().is_some_and(|s| retired_parts.contains(s)))
            })
        });
    }
    if native_occurrences.len() != r.actual_native_occurrence_count
        || logical.len() != r.logical_component_count
    {
        return Err(err(
            "verified cumulative native occurrence/logical component inventory differs",
        ));
    }
    if prior_pin != r.native_checkpoint_sha256 || prior_revision != r.native_revision {
        return Err(err(
            "ordered append proof does not terminate at actual current checkpoint",
        ));
    }
    let manifest = json!({"schema":"tomo.ifc-exact-model-mapping/1","expected_revision":r.native_revision,"mapping":{"project":project,"spatial":spatial,"materials":[],"occurrences":occurrences},"profiles":profiles,"openings":[],"fills":[],"source_occurrences":native_occurrences,"logical_products":logical});
    let mut unlinked_fillings = BTreeMap::new();
    for b in &bindings {
        if matches!(b["ifc_class"].as_str(), Some("door" | "window")) {
            let id = required(b, "component_id")?;
            unlinked_fillings.insert(id.to_owned(),json!({"filling_component_id":id,"ifc_uuid":b["ifc_uuid"],"class":b["ifc_class"],"reason":"native opening relationship export not performed in material mapping"}));
        }
    }
    let unlinked_fillings = unlinked_fillings.into_values().collect::<Vec<_>>();
    let opening_state = if opening_rows.is_empty() && unlinked_fillings.is_empty() {
        "not_requested"
    } else {
        "unlinked_until_native_opening_export_verified"
    };
    let binding = json!({"schema":"tomoai.cad2bim-ifc-source-binding/1","progressive_receipt_sha256":hash_file(receipt)?,"native_checkpoint_sha256":r.native_checkpoint_sha256,"native_revision":r.native_revision,"stages":stages,"append_receipts":append_chain,"retired_components":r.retired_components,"correction_proofs":r.correction_proofs,"components":bindings,"logical_products":logical,"accepted_opening_bindings":opening_rows,"opening_relationship_state":opening_state,"unlinked_filling_components":unlinked_fillings,"physical_registration_verified":physical_registration,"measurement_verified":measurement,"identity_basis":"stable_original_stage_logical_component_id","native_graph_verified":true,"ifc_export_performed":false});
    Ok(Cad2bimIfcMapping {
        manifest,
        source_binding: binding,
    })
}

/// Export actual source-bound openings on an immutable progressive source.
/// The original document remains untouched; only the isolated exchange copy
/// receives verified native cutter geometry.
pub fn export_cad2bim_ifc_progressive(
    receipt: &Path,
    checkpoint: &Path,
    native_cli: &Path,
    pin: &str,
    out: &Path,
) -> Result<OpeningIfcExport> {
    let base = prepare_cad2bim_ifc_progressive_mapping(receipt, checkpoint)?;
    let intents = base.source_binding["accepted_opening_bindings"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    export_bound(receipt, checkpoint, native_cli, pin, out, base, &intents)
}
