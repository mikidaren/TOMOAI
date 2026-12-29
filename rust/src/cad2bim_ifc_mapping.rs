//! Deterministic bridge from accepted, source-bound native CAD2BIM components
//! into the existing TOMO3D IFC export-model manifest. No geometry is authored
//! here and no reference-answer data is consumed.
use crate::types::{ErrorCode, Fault, Result};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{BufReader, Read},
    path::{Component, Path},
};

#[derive(Debug, Clone, Serialize)]
pub struct Cad2bimIfcMapping {
    pub manifest: Value,
    /// Separate source authority; native IFC source metadata must not be called
    /// surveyed/verified merely because the geometry has a standard entity type.
    pub source_binding: Value,
}

pub(crate) fn fault(code: ErrorCode, msg: impl Into<String>) -> Fault {
    Fault::new(code, msg)
}
pub(crate) fn required<'a>(v: &'a Value, field: &str) -> Result<&'a str> {
    v.get(field)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            fault(
                ErrorCode::InvalidIntent,
                format!("accepted CAD2BIM receipt needs {field}"),
            )
        })
}
pub(crate) fn hash_file(path: &Path) -> Result<String> {
    let mut input = BufReader::new(
        File::open(path)
            .map_err(|e| fault(ErrorCode::InvalidIntent, format!("cannot read input: {e}")))?,
    );
    let mut hash = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = input
            .read(&mut buf)
            .map_err(|e| fault(ErrorCode::Unknown, format!("input read failed: {e}")))?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hash.finalize().iter().map(|x| format!("{x:02x}")).collect())
}
pub(crate) fn read_json(path: &Path) -> Result<Value> {
    let input = File::open(path).map_err(|e| {
        fault(
            ErrorCode::InvalidIntent,
            format!("cannot read accepted receipt: {e}"),
        )
    })?;
    serde_json::from_reader(BufReader::new(input)).map_err(|e| {
        fault(
            ErrorCode::InvalidIntent,
            format!("invalid accepted receipt: {e}"),
        )
    })
}
pub(crate) fn uuid(scope: &str, tag: &str, key: &str) -> String {
    // Stable SHA-256-derived RFC 9562 custom UUID (v8), not a fresh random
    // identifier for every export and not a reused native definition UUID.
    let mut h = Sha256::new();
    for s in [scope, tag, key] {
        h.update(s.as_bytes());
        h.update([0]);
    }
    let mut b: [u8; 16] = h.finalize()[..16].try_into().expect("digest has 32 bytes");
    b[6] = (b[6] & 15) | 0x80;
    b[8] = (b[8] & 63) | 0x80;
    let h = b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}
pub(crate) fn logical_product_uuid(component_id: &str) -> String {
    // The accepted logical component ID already derives from physical source
    // records. Receipt/cache paths, analysis hashes and native part allocation
    // are not logical IFC identity.
    uuid(
        "tomoai.cad2bim-logical-product/1",
        "component",
        component_id,
    )
}
pub(crate) fn frame(z: f64) -> Value {
    json!({"origin":{"x":0.,"y":0.,"z":z},"x_axis":{"x":1.,"y":0.,"z":0.},"y_axis":{"x":0.,"y":1.,"z":0.},"normal":{"x":0.,"y":0.,"z":1.}})
}
fn class(s: &str) -> Result<&'static str> {
    Ok(match s {
        "beam" => "beam",
        "slab" => "slab",
        "foundation" | "footing" => "footing",
        "roof" => "roof",
        "column" => "column",
        "wall" => "wall",
        "door" => "door",
        "window" => "window",
        "curtain_wall" => "curtain_wall",
        "stair" => "stair",
        "stair_flight" => "stair_flight",
        "railing" => "railing",
        _ => {
            return Err(fault(
                ErrorCode::Unsupported,
                format!("no unambiguous native IFC class for accepted component {s}"),
            ));
        }
    })
}
#[derive(Clone)]
struct Level {
    elevation_mm: f64,
    basis: Value,
}

fn levels(
    draft: &Value,
    components: &[Value],
    collection: &Value,
) -> Result<BTreeMap<String, Level>> {
    let mut levels = BTreeMap::new();
    if let Some(rows) = draft.get("level_elevations_mm") {
        for row in rows.as_array().ok_or_else(|| {
            fault(
                ErrorCode::InvalidIntent,
                "level_elevations_mm must be explicit rows",
            )
        })? {
            let group = required(row, "level_group")?.to_owned();
            let z = row
                .get("elevation_mm")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite())
                .ok_or_else(|| {
                    fault(
                        ErrorCode::InvalidIntent,
                        "nominal level needs finite elevation_mm",
                    )
                })?;
            let basis = row
                .get("basis")
                .filter(|b| !b.is_null())
                .cloned()
                .ok_or_else(|| {
                    fault(ErrorCode::InvalidIntent, "nominal elevation basis required")
                })?;
            if levels
                .insert(
                    group,
                    Level {
                        elevation_mm: z,
                        basis,
                    },
                )
                .is_some()
            {
                return Err(fault(ErrorCode::InvalidIntent, "ambiguous nominal level"));
            }
        }
        return Ok(levels);
    }
    // Compatibility for old accepted drafts with one explicitly owner-declared
    // level per source. Never infer a storey from its body's minimum Z or from
    // a source file that represents multiple unregistered level groups.
    let src = collection
        .get("sources")
        .and_then(Value::as_array)
        .ok_or_else(|| fault(ErrorCode::InvalidIntent, "source collection has no sources"))?;
    let mut used = BTreeMap::<String, String>::new();
    for component in components {
        let group = required(component, "level_group")?;
        let source_id = required(component, "source_id")?;
        if used
            .get(source_id)
            .is_some_and(|previous| previous != group)
        {
            return Err(fault(
                ErrorCode::Unsupported,
                "source has multiple level groups; accepted explicit level_elevations_mm required",
            ));
        }
        used.insert(source_id.to_owned(), group.to_owned());
        let source = src.iter().find(|s| s["id"] == source_id).ok_or_else(|| {
            fault(
                ErrorCode::Stale,
                "component source absent from pinned collection",
            )
        })?;
        let z = source
            .get("owner_nominal_level_m")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
            .ok_or_else(|| {
                fault(
                    ErrorCode::Unsupported,
                    "no owner nominal level; supply accepted level_elevations_mm",
                )
            })?
            * 1000.;
        if levels
            .get(group)
            .is_some_and(|l: &Level| l.elevation_mm != z)
        {
            return Err(fault(
                ErrorCode::InvalidIntent,
                "sources disagree on nominal level",
            ));
        }
        levels.insert(
            group.to_owned(),
            Level {
                elevation_mm: z,
                basis: json!("owner_nominal_level_m_from_pinned_collection"),
            },
        );
    }
    Ok(levels)
}

/// Read the trusted accepted receipt, its relative pinned source collection and
/// the actual native checkpoint. This prepares only an IFC semantic manifest;
/// the native exporter still independently resolves every occurrence and
/// rejects unsupported geometry or incomplete scene coverage.
pub fn prepare_cad2bim_ifc_mapping(
    draft_receipt: &Path,
    checkpoint: &Path,
) -> Result<Cad2bimIfcMapping> {
    prepare_mapping(draft_receipt, checkpoint, false)
}

/// Explicit factorized standard exchange with one IFC logical product per
/// accepted component and all its original native part occurrences.
pub fn prepare_cad2bim_ifc_factorized_mapping(
    draft_receipt: &Path,
    checkpoint: &Path,
) -> Result<Cad2bimIfcMapping> {
    prepare_mapping(draft_receipt, checkpoint, true)
}

/// These older source-plate receipts describe an actual admitted planar
/// profile, including real inner rings. Native PlanarFacets still validates
/// the exact closed B-Rep; the cardinal-only certificate cannot encode holes.
pub(crate) fn actual_explicit_plate_witness(component: &Value, collection: &Value) -> bool {
    if collection["schema"] != "tomoai.dxf-explicit-source-plate-witness/1"
        || component["class"] != "slab"
        || component["native_binding_verified"] != true
        || !component["actual_source_plate_outer"].is_object()
        || !component["actual_source_void_loops"].is_array()
        || !component["actual_source_top_level"].is_object()
        || component["source_scope_id"].as_str().is_none()
        || !component["nominal_source_plate_profile_mm"]["outer"]
            .as_array()
            .is_some_and(|ring| ring.len() >= 3)
        || !component["nominal_source_plate_profile_mm"]["holes"].is_array()
    {
        return false;
    }
    let mut rows = collection["components"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["component_id"] == component["component_id"]);
    let Some(witness) = rows.next() else {
        return false;
    };
    rows.next().is_none()
        && [
            "class",
            "source_id",
            "source_scope_id",
            "nominal_level_elevation_mm",
            "actual_source_top_level",
            "actual_source_plate_outer",
            "actual_source_void_loops",
            "nominal_source_plate_profile_mm",
            "ifc_geometry_profile",
        ]
        .iter()
        .all(|k| witness[*k] == component[*k])
}

pub(crate) fn actual_foundation_raft_witness(component: &Value, collection: &Value) -> bool {
    actual_explicit_plate_witness(component, collection)
        && component["actual_plate_role"] == "foundation_raft"
        && component["ifc_predefined_type_candidate"] == "BASESLAB"
        && component["source_boundary_verified"] == true
        && collection["components"].as_array().is_some_and(|rows| {
            rows.iter().any(|w| {
                w["component_id"] == component["component_id"]
                    && [
                        "actual_plate_role",
                        "source_level_key",
                        "ifc_predefined_type_candidate",
                        "source_boundary_verified",
                        "architectural_datum_evidence",
                    ]
                    .iter()
                    .all(|k| w[*k] == component[*k])
            })
        })
}

fn prepare_mapping(
    draft_receipt: &Path,
    checkpoint: &Path,
    factorized: bool,
) -> Result<Cad2bimIfcMapping> {
    let draft = read_json(draft_receipt)?;
    if draft["schema"] != "tomoai.dxf-component-draft/1" || draft["native_geometry_written"] != true
    {
        return Err(fault(
            ErrorCode::InvalidIntent,
            "expected actual accepted DXF component draft",
        ));
    }
    let native = &draft["native_result"]["native_document"];
    let pin = required(&draft, "native_checkpoint_sha256")?;
    let actual_pin = hash_file(checkpoint)?;
    if native["native_graph_verified"] != true
        || native["actual_native_document_written"] != true
        || native["native_checkpoint_sha256"] != pin
        || actual_pin != pin
    {
        return Err(fault(
            ErrorCode::Stale,
            "native checkpoint is not the exact accepted component draft",
        ));
    }
    let revision = native["native_revision"]
        .as_u64()
        .ok_or_else(|| fault(ErrorCode::InvalidIntent, "accepted native revision missing"))?;
    let collection_rel = Path::new(required(&draft, "source_collection")?);
    if collection_rel.is_absolute()
        || collection_rel
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err(fault(
            ErrorCode::InvalidIntent,
            "pinned collection must be within the accepted draft",
        ));
    }
    let collection_path = draft_receipt
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(collection_rel);
    let scope = required(&draft, "source_collection_sha256")?;
    if hash_file(&collection_path)? != scope {
        return Err(fault(ErrorCode::Stale, "accepted collection differs"));
    }
    let collection = read_json(&collection_path)?;
    let components = draft["accepted_component_candidates"]
        .as_array()
        .filter(|r| !r.is_empty())
        .ok_or_else(|| {
            fault(
                ErrorCode::Unsupported,
                "no accepted native components to export",
            )
        })?;
    let levels = levels(&draft, components, &collection)?;
    let mut spatial = vec![
        json!({"id":"site","uuid":uuid(scope,"spatial","site"),"name":"Site","parent_id":"project","aggregation_uuid":uuid(scope,"aggregation","site"),"kind":"site","world_frame":frame(0.)}),
        json!({"id":"building","uuid":uuid(scope,"spatial","building"),"name":"Building","parent_id":"site","aggregation_uuid":uuid(scope,"aggregation","building"),"kind":"building","world_frame":frame(0.)}),
    ];
    let mut used_levels = BTreeSet::new();
    let mut used_components = BTreeSet::new();
    let mut used_paths = BTreeSet::new();
    let mut occurrences = Vec::new();
    let mut profiles = Vec::new();
    let mut source_occurrences = Vec::new();
    let mut bindings = Vec::new();
    let mut logical_products = Vec::new();
    for component in components {
        let id = required(component, "component_id")?;
        let label = required(component, "class")?;
        let group = required(component, "level_group")?;
        let level = levels.get(group).ok_or_else(|| {
            fault(
                ErrorCode::Unsupported,
                "component has no explicit nominal storey elevation",
            )
        })?;
        if component
            .get("nominal_level_elevation_mm")
            .is_some_and(|z| z.as_f64() != Some(level.elevation_mm))
        {
            return Err(fault(
                ErrorCode::Stale,
                "component nominal elevation differs from accepted level",
            ));
        }
        if component["native_binding_verified"] != true || !used_components.insert(id) {
            return Err(fault(
                ErrorCode::Stale,
                "component lacks unique accepted native binding",
            ));
        }
        let parts = component["native_occurrences"]
            .as_array()
            .ok_or_else(|| fault(ErrorCode::InvalidIntent, "native occurrence list missing"))?;
        if parts.is_empty() || (!factorized && parts.len() != 1) {
            return Err(fault(
                ErrorCode::Unsupported,
                format!(
                    "logical component {id} has {} native parts; use explicit factorized logical IFC exchange",
                    parts.len()
                ),
            ));
        }
        let mut logical_body_ids = Vec::new();
        let logical_uuid = logical_product_uuid(id);
        for part in parts {
            let source_body = required(part, "source_body_id")?;
            let object = required(part, "object_id")?;
            let path = part["instance_path"]
                .as_array()
                .filter(|p| {
                    !p.is_empty() && p.iter().all(|x| x.as_str().is_some_and(|s| !s.is_empty()))
                })
                .ok_or_else(|| {
                    fault(
                        ErrorCode::InvalidIntent,
                        "native Block occurrence path missing",
                    )
                })?;
            let path_key = serde_json::to_string(&json!([path, object]))
                .map_err(|_| fault(ErrorCode::InvalidIntent, "invalid occurrence path"))?;
            if !used_paths.insert(path_key.clone()) {
                return Err(fault(
                    ErrorCode::Stale,
                    "native occurrence assigned more than once",
                ));
            }
            let key = format!("{id}:{path_key}");
            let body_id = format!("occ-{}", uuid(scope, "occurrence", &key));
            let storey_id = format!("storey-{}", uuid(scope, "level", group));
            let ifc_class = class(label)?;
            // The native exporter validates each original part geometry; no
            // geometry is guessed from the semantic label or reconstructed from a bbox.
            let profile = component
                .get("ifc_geometry_profile")
                .and_then(Value::as_str)
                .unwrap_or("strict_default");
            let source_plate_planar = profile == "cardinal_facets"
                && actual_explicit_plate_witness(component, &collection);
            let profile = if source_plate_planar {
                "planar_facets"
            } else {
                profile
            };
            if !matches!(
                profile,
                "strict_default" | "cardinal_facets" | "advanced_brep" | "planar_facets"
            ) {
                return Err(fault(
                    ErrorCode::InvalidIntent,
                    "unknown IFC geometry profile",
                ));
            }
            let foundation = actual_foundation_raft_witness(component, &collection);
            let mut occurrence = json!({"body_id":body_id,"uuid":uuid(scope,"product",&key),"name":format!("{ifc_class}-{id}"),
            "storey_id":storey_id,"containment_uuid":uuid(scope,"containment",&key),"class":ifc_class,"material":null,"quantity":null});
            if foundation {
                occurrence["predefined_type"] = json!("BASESLAB");
            }
            occurrences.push(occurrence);
            profiles.push(json!({"body_id":body_id,"profile":profile}));
            source_occurrences.push(json!({"body_id":body_id,"source_body_id":source_body,"object_id":object,"instance_path":path}));
            logical_body_ids.push(body_id.clone());
            used_levels.insert(group);
            let final_uuid = if factorized {
                logical_uuid.clone()
            } else {
                uuid(scope, "product", &key)
            };
            let mut binding = json!({"component_id":id,"ifc_body_id":body_id,"ifc_uuid":final_uuid,"ifc_class":ifc_class,
          "nominal_level_group":group,"nominal_elevation_mm":level.elevation_mm,"level_basis":level.basis,
          "semantic_verified":component["semantic_verified"],"native_occurrence":part,
          "source_segment_references":component["source_segment_references"],"vertical_dimension_basis":component["vertical_dimension_basis"]});
            if foundation {
                binding["ifc_predefined_type"] = json!("BASESLAB");
                binding["actual_plate_role"] = component["actual_plate_role"].clone();
                binding["actual_source_top_level"] = component["actual_source_top_level"].clone();
            }
            if source_plate_planar {
                binding["ifc_exchange_profile"] = json!("planar_facets");
                binding["ifc_exchange_profile_basis"] =
                    json!("actual_explicit_native_plate_profile_and_inner_rings");
            }
            if factorized {
                binding["binding_kind"] = json!("native_part_of_logical_ifc_product");
                binding["local_geometry_check_uuid"] = json!(uuid(scope, "product", &key));
            }
            bindings.push(binding);
        }
        logical_products.push(json!({"uuid":logical_uuid,"body_ids":logical_body_ids}));
    }
    for group in used_levels {
        let level = &levels[group];
        let id = format!("storey-{}", uuid(scope, "level", group));
        spatial.push(json!({"id":id,"uuid":uuid(scope,"storey",group),"name":group,"parent_id":"building","aggregation_uuid":uuid(scope,"level-aggregation",group),"kind":"storey","world_frame":frame(level.elevation_mm/1000.)}));
    }
    if !factorized
        && draft
            .get("accepted_opening_bindings")
            .and_then(Value::as_array)
            .is_some_and(|v| !v.is_empty())
    {
        return Err(fault(
            ErrorCode::Unsupported,
            "accepted opening geometry needs explicit native host/cutter/fill mapping; do not omit it",
        ));
    }
    let mut manifest = json!({"schema":"tomo.ifc-exact-model-mapping/1","expected_revision":revision,
      "mapping":{"project":{"id":"project","uuid":uuid(scope,"project","project"),"name":"CAD2BIM reconstruction"},"spatial":spatial,"materials":[],"occurrences":occurrences},
      "profiles":profiles,"openings":[],"fills":[],"source_occurrences":source_occurrences});
    if factorized {
        manifest["logical_products"] = json!(logical_products);
    }
    let mut source_binding = json!({"schema":"tomoai.cad2bim-ifc-source-binding/1","component_draft_sha256":hash_file(draft_receipt)?,
        "source_collection_sha256":scope,"native_checkpoint_sha256":actual_pin,"native_revision":revision,
        "native_geometry_written":true,"ifc_export_performed":false,"measurement_verified":draft["measurement_verified"],
        "physical_registration_verified":draft["physical_registration_verified"],"ifc_material_mapping":"not declared; original native material remains in checkpoint",
        "unresolved_candidate_count":draft["unresolved_component_candidates"].as_array().map(Vec::len),
        "components":bindings});
    if factorized {
        source_binding["logical_products"] = manifest["logical_products"].clone();
        source_binding["identity_basis"] = json!("stable_accepted_logical_component_id");
    }
    if factorized {
        let openings = draft["accepted_opening_bindings"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        source_binding["accepted_opening_bindings"] = json!(openings);
        source_binding["opening_relationship_state"] = json!(if openings.is_empty() {
            "not_requested"
        } else {
            "source_bound_but_not_native_ifc_linked"
        });
    }
    Ok(Cad2bimIfcMapping {
        manifest,
        source_binding,
    })
}
