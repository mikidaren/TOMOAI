//! Actual source-bound logical openings: prepare native cutter B-Reps in a new
//! exchange checkpoint and let the native IFC writer verify the actual net
//! host/filling relationship. Original authored CAD models are never written.
use crate::{
    cad2bim_ifc_mapping::{
        fault, frame, hash_file, logical_product_uuid, prepare_cad2bim_ifc_factorized_mapping,
        read_json, required, uuid, Cad2bimIfcMapping,
    },
    types::{ErrorCode, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NativeRoughOpeningMm {
    pub origin_mm: [i64; 3],
    pub size_mm: [i64; 3],
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcceptedIfcOpeningBinding {
    pub opening_id: String,
    pub host_component_id: String,
    pub filling_component_id: Option<String>,
    pub rough_opening_mm: NativeRoughOpeningMm,
    pub source_references: Vec<Value>,
    pub native_host_binding_verified: bool,
}
#[derive(Debug, Clone, Serialize)]
pub struct OpeningIfcExport {
    pub ifc: PathBuf,
    pub mapping: PathBuf,
    pub exchange_checkpoint: PathBuf,
    pub result: Value,
}
fn fail(message: impl Into<String>) -> crate::types::Fault {
    fault(ErrorCode::InvalidIntent, message)
}
fn write(path: &Path, v: &Value) -> Result<()> {
    fs::write(
        path,
        serde_json::to_vec_pretty(v).map_err(|e| fail(e.to_string()))?,
    )
    .map_err(|e| fail(e.to_string()))
}
fn native(cli: &Path, out: &Path, args: &[&std::ffi::OsStr], label: &str) -> Result<Value> {
    let stdout = out.join(format!("{label}.stdout.json"));
    let stderr = out.join(format!("{label}.stderr.txt"));
    let status = Command::new(cli)
        .args(args)
        .current_dir(out)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::from(
            File::create(&stdout).map_err(|e| fail(e.to_string()))?,
        ))
        .stderr(Stdio::from(
            File::create(&stderr).map_err(|e| fail(e.to_string()))?,
        ))
        .status()
        .map_err(|e| fail(format!("native process could not launch: {e}")))?;
    if !status.success() {
        return Err(fault(
            ErrorCode::Unsupported,
            format!(
                "native {label}: {}",
                fs::read_to_string(&stderr).unwrap_or_default()
            ),
        ));
    }
    let v = read_json(&stdout)?;
    if v["ok"] != true {
        return Err(fail("native exchange missing success receipt"));
    }
    Ok(v)
}
fn rows(v: &Value) -> Result<&Vec<Value>> {
    v.as_array()
        .ok_or_else(|| fail("accepted binding rows missing"))
}
fn push(v: &mut Value, row: Value) -> Result<()> {
    v.as_array_mut()
        .ok_or_else(|| fail("native mapping rows missing"))?
        .push(row);
    Ok(())
}
fn bind_intents(
    base: &Cad2bimIfcMapping,
    raw: &[Value],
) -> (Vec<AcceptedIfcOpeningBinding>, Vec<Value>) {
    let mut admitted = Vec::new();
    let mut unlinked = Vec::new();
    let mut ids = BTreeSet::new();
    let members = base.source_binding["components"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let known = members
        .iter()
        .filter_map(|b| Some((b["component_id"].as_str()?, b["ifc_class"].as_str()?)))
        .collect::<BTreeMap<_, _>>();
    for row in raw {
        let parsed = serde_json::from_value::<AcceptedIfcOpeningBinding>(row.clone());
        match parsed {
            Ok(b) if !b.opening_id.is_empty() && !b.source_references.is_empty() && b.native_host_binding_verified
               && known.get(b.host_component_id.as_str())==Some(&"wall")
               && b.filling_component_id.as_ref().is_none_or(|id|matches!(known.get(id.as_str()),Some(&"door"|&"window")))
               && b.rough_opening_mm.size_mm.iter().all(|s|*s>0)
               && (0..3).all(|i|b.rough_opening_mm.origin_mm[i].checked_add(b.rough_opening_mm.size_mm[i]).is_some())
               && ids.insert(b.opening_id.clone())=>admitted.push(b),
            _=>unlinked.push(json!({"binding":row,"reason":"missing actual source-bound rough opening, verified net host/fill identity or supported integer-mm geometry"}))
        }
    }
    (admitted, unlinked)
}
fn logical_member<'a>(base: &'a Cad2bimIfcMapping, id: &str) -> Result<&'a Value> {
    rows(&base.source_binding["components"])?
        .iter()
        .find(|b| b["component_id"] == id)
        .ok_or_else(|| fail("logical member absent"))
}
fn with_cutters(
    base: &Cad2bimIfcMapping,
    bindings: &[AcceptedIfcOpeningBinding],
) -> Result<(Value, Value)> {
    let mut m = base.manifest.clone();
    let rev = m["expected_revision"]
        .as_u64()
        .ok_or_else(|| fail("native revision missing"))?;
    let mut commands = Vec::new();
    let mut logical_openings = Vec::new();
    for b in bindings {
        let host = logical_member(base, &b.host_component_id)?;
        let host_uuid = required(host, "ifc_uuid")?;
        let fill = b
            .filling_component_id
            .as_ref()
            .map(|id| {
                logical_member(base, id).and_then(|v| required(v, "ifc_uuid").map(str::to_owned))
            })
            .transpose()?;
        let real_host = rows(&m["mapping"]["occurrences"])?
            .iter()
            .find(|r| r["body_id"] == host["ifc_body_id"])
            .ok_or_else(|| fail("native host occurrence missing"))?;
        let storey = required(real_host, "storey_id")?.to_owned();
        let opening_uuid = uuid("tomoai.logical-opening/1", "opening", &b.opening_id);
        let cutter_id = format!("ifc-opening-cutter-{opening_uuid}");
        let a = b.rough_opening_mm.origin_mm;
        let size = b.rough_opening_mm.size_mm;
        let max = std::array::from_fn::<_, 3, _>(|i| a[i] + size[i]);
        commands.push(json!({"type":"box_bounds_mm","id":cutter_id,"min_mm":a,"max_mm":max}));
        push(
            &mut m["mapping"]["occurrences"],
            json!({"body_id":cutter_id,"uuid":uuid(&opening_uuid,"local-geometry-check","cutter"),"name":"Native opening cutter","storey_id":storey,"containment_uuid":uuid(&opening_uuid,"local-containment","cutter"),"class":"building_element_proxy","material":null,"quantity":null}),
        )?;
        push(
            &mut m["profiles"],
            json!({"body_id":cutter_id,"profile":"strict_default"}),
        )?;
        logical_openings.push(json!({"uuid":opening_uuid,"cutter_body_id":cutter_id,"host_product_uuid":host_uuid,"void_relation_uuid":uuid(&opening_uuid,"relation","void"),"filling_product_uuid":fill,"fill_relation_uuid":fill.as_ref().map(|_|uuid(&opening_uuid,"relation","fill"))}));
    }
    m["logical_openings"] = json!(logical_openings);
    Ok((
        m,
        json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":rev,"commands":commands}),
    ))
}

pub(crate) fn export_bound(
    source: &Path,
    checkpoint: &Path,
    native_cli: &Path,
    pin: &str,
    out: &Path,
    base: Cad2bimIfcMapping,
    raw_bindings: &[Value],
) -> Result<OpeningIfcExport> {
    let source = fs::canonicalize(source).map_err(|e| fail(e.to_string()))?;
    let cp = fs::canonicalize(checkpoint).map_err(|e| fail(e.to_string()))?;
    let cli = fs::canonicalize(native_cli).map_err(|e| fail(e.to_string()))?;
    let cp_pin = hash_file(&cp)?;
    let receipt_pin = hash_file(&source)?;
    if base.source_binding["native_checkpoint_sha256"] != cp_pin || hash_file(&cli)? != pin {
        return Err(fault(
            ErrorCode::Stale,
            "opening export source or native pin differs",
        ));
    }
    fs::create_dir(out).map_err(|e| {
        fail(format!(
            "fresh isolated opening exchange directory required: {e}"
        ))
    })?;
    let out = fs::canonicalize(out).map_err(|e| fail(e.to_string()))?;
    let (links, mut unlinked) = bind_intents(&base, raw_bindings);
    let mut binding = base.source_binding.clone();
    let mut manifest = base.manifest.clone();
    let mut exchange = cp.clone();
    let mut linked = Vec::new();
    let ifc = out.join("model.ifc");
    let mapping = out.join("mapping.json");
    // Preserve rejected local receipts and retry material-only only if the
    // actual opening route refuses before publishing a file. There is no model
    // provider call and no source-document write.
    let linked_attempt = (|| -> Result<Option<Value>> {
        if links.is_empty() {
            return Ok(None);
        }
        let (mut enriched, batch) = with_cutters(&base, &links)?;
        let batch_path = out.join("cutter.batch.json");
        write(&batch_path, &batch)?;
        let next = out.join("exchange.checkpoint.json");
        let mut args = vec![
            "kernel".as_ref(),
            "apply".as_ref(),
            "--checkpoint-in".as_ref(),
            cp.as_os_str(),
            "--commands".as_ref(),
            batch_path.as_os_str(),
            "--checkpoint-out".as_ref(),
            next.as_os_str(),
        ];
        // A compact source can be much larger than the legacy byte budget if
        // expanded. The isolated exchange copy stays compact explicitly.
        if base.source_binding["native_checkpoint_schema"] == "tomo.session-history/7" {
            crate::reference_runner::native_checkpoint_context::require_compact_apply_carrier(
                &cli, pin,
            )?;
            args.push(std::ffi::OsStr::new("--checkpoint-schema"));
            args.push(std::ffi::OsStr::new("compact"));
        }
        let receipt = native(&cli, &out, &args, "native-cutter")?;
        let revision = base.manifest["expected_revision"].as_u64().unwrap() + links.len() as u64;
        if receipt["revision"].as_u64() != Some(revision)
            || receipt["body_count"].as_u64() != Some(links.len() as u64)
        {
            return Err(fail("native cutter checkpoint receipt mismatch"));
        }
        enriched["expected_revision"] = json!(revision);
        let staged = out.join("opening-mapping.json");
        write(&staged, &enriched)?;
        let export = native(
            &cli,
            &out,
            &[
                "ifc".as_ref(),
                "export-model".as_ref(),
                next.as_os_str(),
                "--mapping".as_ref(),
                staged.as_os_str(),
                "--out".as_ref(),
                ifc.as_os_str(),
            ],
            "native-opening-ifc",
        )?;
        if export["complete_scene_export"] != true
            || export["opening_cutter_count"].as_u64() != Some(links.len() as u64)
            || export["logical_openings"] != enriched["logical_openings"]
        {
            return Err(fail("native opening export receipt mismatch"));
        }
        manifest = enriched;
        exchange = next;
        linked = links.clone();
        Ok(Some(export))
    })();
    let native_receipt = match linked_attempt {
        Ok(Some(v)) => v,
        outcome => {
            if ifc.exists() {
                return Err(fail("uncertain native opening output; retain isolated evidence without replacing it"));
            }
            if let Err(e) = outcome {
                for l in &links {
                    unlinked.push(json!({"binding":l,"reason":format!("actual opening geometry/relationship refused: {e:?}")}));
                }
            }
            write(&mapping, &manifest)?;
            native(
                &cli,
                &out,
                &[
                    "ifc".as_ref(),
                    "export-model".as_ref(),
                    cp.as_os_str(),
                    "--mapping".as_ref(),
                    mapping.as_os_str(),
                    "--out".as_ref(),
                    ifc.as_os_str(),
                ],
                "native-material-ifc",
            )?
        }
    };
    if native_receipt["complete_scene_export"] != true
        || !ifc.is_file()
        || hash_file(&cp)? != cp_pin
        || hash_file(&source)? != receipt_pin
        || hash_file(&cli)? != pin
    {
        return Err(fault(
            ErrorCode::Stale,
            "actual exchange output or source changed",
        ));
    }
    write(&mapping, &manifest)?;
    binding["linked_opening_bindings"] = json!(linked);
    binding["unlinked_opening_bindings"] = json!(unlinked);
    let linked_fillings = linked
        .iter()
        .filter_map(|b| b.filling_component_id.as_deref())
        .collect::<BTreeSet<_>>();
    let mut missing_fillings = BTreeMap::new();
    for b in rows(&binding["components"])? {
        let id = required(b, "component_id")?;
        if matches!(b["ifc_class"].as_str(), Some("door" | "window"))
            && !linked_fillings.contains(id)
        {
            missing_fillings.insert(id.to_owned(),json!({"filling_component_id":id,"ifc_uuid":b["ifc_uuid"],"class":b["ifc_class"],"reason":"no verified actual opening/host relation; logical filling geometry exported without fabricated link"}));
        }
    }
    let missing_fillings = missing_fillings.into_values().collect::<Vec<_>>();
    binding["unlinked_filling_components"] = json!(missing_fillings);
    binding["opening_relationship_state"] =
        json!(if raw_bindings.is_empty() && missing_fillings.is_empty() {
            "not_requested"
        } else if unlinked.is_empty() && missing_fillings.is_empty() {
            "linked"
        } else {
            "partial_or_unlinked"
        });
    binding["exchange_checkpoint_sha256"] = json!(hash_file(&exchange)?);
    let binding_path = out.join("source-binding.json");
    write(&binding_path, &binding)?;
    let result = json!({"schema":"tomoai.cad2bim-ifc-opening-exchange/1","actual_ifc_exported":true,"source_checkpoint_sha256":cp_pin,"source_receipt_sha256":receipt_pin,"exchange_checkpoint_sha256":hash_file(&exchange)?,"ifc_sha256":hash_file(&ifc)?,"native_receipt":native_receipt,"linked_openings":linked.len(),"unlinked_openings":unlinked.len(),"unlinked_filling_components":missing_fillings.len(),"source_unchanged":true,"independent_ifc_verification_performed":false});
    write(&out.join("result.json"), &result)?;
    Ok(OpeningIfcExport {
        ifc,
        mapping,
        exchange_checkpoint: exchange,
        result,
    })
}

/// Existing accepted DXF material components; missing opening bindings are
/// retained as unresolved while actual material products can still export.
pub fn export_accepted_cad2bim_ifc_openings(
    draft: &Path,
    checkpoint: &Path,
    native_cli: &Path,
    pin: &str,
    out: &Path,
) -> Result<OpeningIfcExport> {
    let base = prepare_cad2bim_ifc_factorized_mapping(draft, checkpoint)?;
    let d = read_json(draft)?;
    let intents = d["accepted_opening_bindings"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    export_bound(draft, checkpoint, native_cli, pin, out, base, &intents)
}

/// The actual typed native door family has no artificial DXF receipt: adapt its
/// genuine host/door member bindings to the same linked opening exchange.
pub fn export_native_door_family_ifc(
    receipt: &Path,
    checkpoint: &Path,
    nominal_storey_mm: i64,
    native_cli: &Path,
    pin: &str,
    out: &Path,
) -> Result<OpeningIfcExport> {
    let r = read_json(receipt)?;
    let doc = &r["native_document"];
    let proof = &r["single_leaf_door_family_proof"];
    let cp_pin = hash_file(checkpoint)?;
    if r["actual_geometry_generated"] != true
        || doc["native_graph_verified"] != true
        || doc["native_checkpoint_sha256"] != cp_pin
    {
        return Err(fail("actual door family source checkpoint mismatch"));
    }
    let relations = rows(&proof["native_relations"])?;
    if proof["state"] != "cold_hosted_door_assembly_verified"
        || relations.is_empty()
        || proof["verified_host_door_pairs"].as_u64() != Some(relations.len() as u64)
    {
        return Err(fail("actual door family host/door proof missing"));
    }
    let scope = required(&r, "candidate_sha256")?;
    let source_pin = hash_file(receipt)?;
    let mut occurrences = Vec::new();
    let mut profiles = Vec::new();
    let mut parts = Vec::new();
    let mut logical = Vec::new();
    let mut bindings = Vec::new();
    let mut openings = Vec::new();
    for rel in relations {
        let key = required(rel, "occurrence_key")?;
        let family = required(rel, "family_id")?;
        let mut component_ids = Vec::new();
        for (role, cls) in [("host", "wall"), ("door", "door")] {
            let n = &rel[role];
            let root = required(n, "instance_uuid")?;
            let comp = format!("{family}:{scope}:{key}:{role}");
            let final_uuid = logical_product_uuid(&comp);
            let mut ids = Vec::new();
            for member in rows(&n["members"])? {
                let source_body = required(member, "body_id")?;
                let object = required(member, "object_uuid")?;
                let id = format!(
                    "part-{}",
                    uuid(scope, "native-part", &format!("{root}:{object}"))
                );
                occurrences.push(json!({"body_id":id,"uuid":uuid(scope,"local-part",&id),"name":format!("{role}-{key}"),"storey_id":"storey","containment_uuid":uuid(scope,"local-containment",&id),"class":cls,"material":null,"quantity":null}));
                profiles.push(json!({"body_id":id,"profile":"strict_default"}));
                parts.push(json!({"body_id":id,"source_body_id":source_body,"object_id":object,"instance_path":[root]}));
                bindings.push(json!({"component_id":comp,"ifc_body_id":id,"ifc_uuid":final_uuid,"ifc_class":cls,"native_occurrence":{"source_body_id":source_body,"object_id":object,"instance_path":[root]},"source_receipt_sha256":source_pin,"binding_kind":"native_part_of_logical_ifc_product"}));
                ids.push(id);
            }
            logical.push(json!({"uuid":final_uuid,"body_ids":ids}));
            component_ids.push(comp);
        }
        openings.push(json!({"opening_id":format!("{family}:{scope}:{key}:rough-opening"),"host_component_id":component_ids[0],"filling_component_id":component_ids[1],"rough_opening_mm":rel["rough_opening_mm"],"source_references":[{"family_receipt_sha256":source_pin,"occurrence_key":key}],"native_host_binding_verified":true}));
    }
    let manifest = json!({"schema":"tomo.ifc-exact-model-mapping/1","expected_revision":doc["native_revision"],
        "mapping":{"project":{"id":"project","uuid":uuid(scope,"project","project"),"name":"Native door family"},
        "spatial":[{"id":"site","uuid":uuid(scope,"site","site"),"name":"Site","parent_id":"project","aggregation_uuid":uuid(scope,"aggregation","site"),"kind":"site","world_frame":frame(0.)},
        {"id":"building","uuid":uuid(scope,"building","building"),"name":"Building","parent_id":"site","aggregation_uuid":uuid(scope,"aggregation","building"),"kind":"building","world_frame":frame(0.)},
        {"id":"storey","uuid":uuid(scope,"storey","storey"),"name":"Declared nominal level","parent_id":"building","aggregation_uuid":uuid(scope,"aggregation","storey"),"kind":"storey","world_frame":frame(nominal_storey_mm as f64/1000.)}],
        "materials":[],"occurrences":occurrences},"profiles":profiles,"openings":[],"fills":[],"source_occurrences":parts,"logical_products":logical});
    let source_binding = json!({"schema":"tomoai.cad2bim-ifc-source-binding/1","native_checkpoint_sha256":cp_pin,"family_receipt_sha256":source_pin,"components":bindings,"logical_products":logical,"nominal_storey_mm":nominal_storey_mm,"measurement_verified":false});
    export_bound(
        receipt,
        checkpoint,
        native_cli,
        pin,
        out,
        Cad2bimIfcMapping {
            manifest,
            source_binding,
        },
        &openings,
    )
}
