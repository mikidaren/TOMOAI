//! Deterministic, isolated nominal material draft from actual multi-DXF source
//! candidates. The ordinary native component-layout compiler remains geometry authority.
use crate::{
    component_layout::prepare_component_layout,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    native: PathBuf,
    native_sha256: String,
    out: PathBuf,
    sources: Vec<Value>,
    vertical_rules: BTreeMap<String, VerticalRule>,
    #[serde(default)]
    allow_nominal_band_end_closure: bool,
    allow_isolated_draft: bool,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct VerticalRule {
    base_offset_mm: i64,
    height_mm: i64,
}
#[derive(Clone)]
struct Pick {
    candidate: Value,
    source_id: String,
    class: String,
    minimum: [i64; 3],
    maximum: [i64; 3],
    group: String,
    level_elevation_mm: i64,
    residual_mm: f64,
    closure_assumed: bool,
}
fn bad(s: impl Into<String>) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn save(p: &Path, v: &Value) -> Result<()> {
    let raw = serde_json::to_vec(v).map_err(|_| bad("source draft receipt encoding"))?;
    std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(p)
        .and_then(|mut f| std::io::Write::write_all(&mut f, &raw))
        .map_err(|_| bad("new source draft receipt publication"))
}
fn role(class: &str) -> Option<&'static str> {
    match class {
        "beam" => Some("facade_frame"),
        "column" => Some("pilotis"),
        "slab" | "foundation" => Some("floor"),
        "roof" => Some("roof"),
        "wall" => Some("wall"),
        _ => None,
    }
}
fn point(v: &Value) -> Option<[f64; 2]> {
    Some([v[0].as_f64()?, v[1].as_f64()?])
}
fn mm(n: f64) -> Option<(i64, f64)> {
    mm_with_operand_scale(n, n.abs())
}
fn mm_with_operand_scale(n: f64, operand_scale_m: f64) -> Option<(i64, f64)> {
    let v = n * 1000.;
    let rounded = v.round();
    // Only remove arithmetic roundoff in an explicitly nominal integer-mm
    // chart; record maximum residual. Do not snap geometric nonintegral values.
    let error = (v - rounded).abs();
    (v.is_finite()
        && rounded.abs() <= 1_000_000_000.
        && error <= 64. * f64::EPSILON * (operand_scale_m * 1000.).max(v.abs()).max(1.))
    .then_some((rounded as i64, error))
}
fn map_rectangle(rect: &Value, source: &Value) -> Option<([[i64; 2]; 2], f64)> {
    let lo = point(&rect[0])?;
    let hi = point(&rect[1])?;
    let matrix = source["nominal_transform_to_reference_m"]["linear_matrix"].as_array();
    let linear = if source["registration_state"] == "nominal_reference_source" {
        [[1., 0.], [0., 1.]]
    } else if source["registration_state"] == "nominal_automatic_candidate" {
        let m = matrix?;
        [point(&m[0])?, point(&m[1])?]
    } else {
        return None;
    };
    let translation = if source["registration_state"] == "nominal_reference_source" {
        [0., 0.]
    } else {
        point(&source["nominal_transform_to_reference_m"]["translation_m"])?
    };
    let mut points = BTreeSet::new();
    let mut residual: f64 = 0.;
    let (mut min, mut max) = ([i64::MAX; 2], [i64::MIN; 2]);
    for x in [lo[0], hi[0]] {
        for y in [lo[1], hi[1]] {
            let mut p = [0; 2];
            for axis in 0..2 {
                let ax = linear[axis][0] * x;
                let ay = linear[axis][1] * y;
                let t = translation[axis];
                let (v, e) = mm_with_operand_scale(ax + ay + t, ax.abs() + ay.abs() + t.abs())?;
                p[axis] = v;
                residual = residual.max(e);
                min[axis] = min[axis].min(v);
                max[axis] = max[axis].max(v);
            }
            points.insert(p);
        }
    }
    if min[0] >= max[0]
        || min[1] >= max[1]
        || points
            != BTreeSet::from([
                [min[0], min[1]],
                [min[0], max[1]],
                [max[0], min[1]],
                [max[0], max[1]],
            ])
    {
        return None;
    }
    Some(([min, max], residual))
}
fn overlap(a: &Pick, b: &Pick) -> bool {
    (0..3).all(|i| a.minimum[i].max(b.minimum[i]) < a.maximum[i].min(b.maximum[i]))
}
fn source_ref_key(v: &Value) -> String {
    json!([
        v["source_sha256"],
        v["record"],
        v["segment"],
        v["occurrence_path"]
    ])
    .to_string()
}
fn unresolved(row: &Value, reason: &str) -> Value {
    json!({"component_candidate_id":row["component_candidate_id"],"semantic_candidates":row["semantic_candidates"],"reason":reason})
}
pub fn run_draft_request(raw: &[u8]) -> Result<Value> {
    let v = crate::request::strict_json_bounded(raw, 1024 * 1024)
        .map_err(|_| bad("DXF draft request JSON"))?;
    let req: Request = serde_json::from_value(v).map_err(|_| bad("DXF draft request fields"))?;
    if req.schema != "tomoai.dxf-component-draft-request/1"
        || !req.allow_isolated_draft
        || !req.out.is_absolute()
        || req.sources.is_empty()
    {
        return Err(bad("explicit new isolated DXF concept required"));
    }
    fs::create_dir(&req.out).map_err(|_| bad("fresh isolated DXF output required"))?;
    let collection_request = json!({"schema":"tomoai.dxf-reference-collection-request/1","native":req.native,
        "native_sha256":req.native_sha256,"out":req.out.join("collection"),"sources":req.sources});
    let collection = crate::dxf_reference_collection::run_collection_request(
        &serde_json::to_vec(&collection_request).map_err(|_| bad("collection request"))?,
    )?;
    let collection_pin = crate::reference_runner::digest_file(
        &req.out.join("collection/collection.json"),
        128 * 1024 * 1024,
    )?;
    let mut inventories = Vec::new();
    let mut picked = Vec::<Pick>::new();
    let mut pending = Vec::new();
    let mut group_by_z = BTreeMap::<i64, String>::new();
    for (i, source) in req.sources.iter().enumerate() {
        let id = source["id"].as_str().ok_or_else(|| bad("source id"))?;
        let registration = collection["sources"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|r| r["id"] == source["id"])
            .ok_or_else(|| bad("actual source registration missing"))?;
        let path = req.out.join(format!("source-{:03}", i + 1));
        let r = json!({"schema":"tomoai.dxf-semantic-inventory-request/1","source_id":id,"drawing":source["path"],"source_sha256":source["sha256"],
            "native":req.native,"native_sha256":req.native_sha256,"out":path,"unit_assumption":source["unit_assumption"],
            "owner_nominal_level_m":source["owner_nominal_level_m"]});
        let inventory = crate::dxf_semantic_inventory::run_inventory_request(
            &serde_json::to_vec(&r).map_err(|_| bad("inventory request"))?,
        )?;
        let inventory_pin = crate::reference_runner::digest_file(
            &path.join("semantic-inventory.json"),
            128 * 1024 * 1024,
        )?;
        inventories.push(json!({"source_id":id,"source_sha256":source["sha256"],"inventory_sha256":inventory_pin,
            "inventory_relative_leaf":format!("source-{:03}/semantic-inventory.json",i+1),"all_native_pages_read":inventory["all_native_pages_read"]}));
        let z = source["owner_nominal_level_m"].as_f64().unwrap_or(0.);
        let z_mm = mm(z).map(|(n, _)| n);
        let group = z_mm.map(|z| {
            let n = group_by_z.len() + 1;
            group_by_z
                .entry(z)
                .or_insert_with(|| format!("level-{n}"))
                .clone()
        });
        let candidates = &inventory["component_candidates"];
        let bands = candidates["parallel_band_candidates"]
            .as_array()
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        let mut incidence = BTreeMap::<String, usize>::new();
        for band in &bands {
            for r in band["source_segment_references"]
                .as_array()
                .into_iter()
                .flatten()
            {
                *incidence.entry(source_ref_key(r)).or_default() += 1;
            }
        }
        let mut covered = BTreeSet::new();
        for (row, band) in bands.iter().map(|r| (*r, true)).chain(
            candidates["connected_line_candidates"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|r| (r, false)),
        ) {
            let refs = row["source_segment_references"]
                .as_array()
                .expect("trusted candidate refs");
            if !band && refs.iter().all(|r| covered.contains(&source_ref_key(r))) {
                continue;
            }
            let classes = row["semantic_candidates"]
                .as_array()
                .expect("trusted semantic candidates");
            let Some(class) = classes
                .first()
                .and_then(Value::as_str)
                .filter(|_| classes.len() == 1)
            else {
                pending.push(unresolved(row, "ambiguous_class"));
                continue;
            };
            if role(class).is_none() {
                pending.push(unresolved(
                    row,
                    "class_requires_additional_symbol_opening_or_vertical_topology",
                ));
                continue;
            }
            let Some(rule) = req.vertical_rules.get(class).filter(|r| r.height_mm > 0) else {
                pending.push(unresolved(
                    row,
                    "vertical_dimension_requires_adjustable_rule",
                ));
                continue;
            };
            if !inventory["all_native_pages_read"]
                .as_bool()
                .unwrap_or(false)
            {
                pending.push(unresolved(row, "source_inventory_incomplete"));
                continue;
            }
            if band
                && (!req.allow_nominal_band_end_closure
                    || refs.iter().any(|r| incidence[&source_ref_key(r)] != 1))
            {
                pending.push(unresolved(
                    row,
                    "parallel_band_competing_or_end_closure_not_assumed",
                ));
                continue;
            }
            let rect = if band {
                &row["nominal_overlap_bounds_xy_m"]
            } else {
                &row["nominal_exact_cardinal_rectangle_xy_m"]
            };
            let Some((bounds, err)) = map_rectangle(rect, registration) else {
                pending.push(unresolved(
                    row,
                    "open_nonrectangular_or_unregistered_profile",
                ));
                continue;
            };
            let Some((z, group)) = z_mm.zip(group.clone()) else {
                pending.push(unresolved(
                    row,
                    "nominal_level_requires_general_coordinate_support",
                ));
                continue;
            };
            let (Some(base), Some(top)) = (
                z.checked_add(rule.base_offset_mm),
                z.checked_add(rule.base_offset_mm)
                    .and_then(|x| x.checked_add(rule.height_mm)),
            ) else {
                pending.push(unresolved(row, "vertical_rule_out_of_range"));
                continue;
            };
            if band {
                covered.extend(refs.iter().map(source_ref_key));
            }
            picked.push(Pick {
                candidate: row.clone(),
                source_id: id.into(),
                class: class.into(),
                minimum: [bounds[0][0], bounds[0][1], base],
                maximum: [bounds[1][0], bounds[1][1], top],
                group,
                level_elevation_mm: z,
                residual_mm: err,
                closure_assumed: band,
            });
        }
    }
    // Native layout material may not double-occupy space. Retain actual
    // conflicting candidates for ordinary design resolution; don't invent cuts.
    let mut conflicts = BTreeSet::new();
    for i in 0..picked.len() {
        for j in i + 1..picked.len() {
            if overlap(&picked[i], &picked[j]) {
                conflicts.insert(i);
                conflicts.insert(j);
            }
        }
    }
    let mut prototypes = Vec::new();
    let mut instances = Vec::new();
    let mut semantic = Vec::new();
    for (i, p) in picked.iter().enumerate() {
        if conflicts.contains(&i) {
            pending.push(unresolved(
                &p.candidate,
                "overlapping_candidate_requires_join_or_scope_resolution",
            ));
            continue;
        }
        let key = format!("component-{}", i + 1);
        let size: [i64; 3] = std::array::from_fn(|a| p.maximum[a] - p.minimum[a]);
        prototypes.push(json!({"key":key,"extent_mm":size,"parts":[{"key":"material","role":role(&p.class).unwrap(),"rect":{"origin_mm":[0,0,0],"size_mm":size},
            "repeats":[],"material":"nominal","basis":"explicit_concept_assumption","photo_region_note":"Source horizontal outline or explicit nominal parallel band; vertical dimension is adjustable."}],"protected_voids":[]}));
        instances.push(json!({"key":key,"prototype":key,"group":p.group,"origin_mm":p.minimum}));
        semantic.push(json!({"component_id":p.candidate["component_candidate_id"],"class":p.class,"source_id":p.source_id,
            "source_segment_references":p.candidate["source_segment_references"],"geometry_basis":p.candidate["geometry_basis"],"nominal_band_end_closure_assumed":p.closure_assumed,
            "native_instance_key":key,"nominal_world_bounds_mm":[p.minimum,p.maximum],"coordinate_roundoff_residual_mm":p.residual_mm,
            "level_group":p.group,"nominal_level_elevation_mm":p.level_elevation_mm,"vertical_dimension_basis":"explicit_adjustable_rule","semantic_verified":false}));
    }
    let mut result = json!({"schema":"tomoai.dxf-component-draft/1","source_collection":"collection/collection.json","source_collection_sha256":collection_pin,
        "source_inventories":inventories,"level_elevations_mm":group_by_z.iter().map(|(z,g)|json!({"level_group":g,"elevation_mm":z,"basis":"owner_nominal_level_or_adjustable_zero_datum"})).collect::<Vec<_>>(),"accepted_component_candidates":semantic,"unresolved_component_candidates":pending,
        "native_geometry_written":false,"physical_registration_verified":false,"measurement_verified":false,"provider_calls":0});
    if !prototypes.is_empty() {
        let layout = json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"dxf-concept",
            "evidence":{"kind":"explicit_concept"},"materials":[{"key":"nominal","rgb":[210,210,210]}],"prototypes":prototypes,"instances":instances});
        let plan = prepare_component_layout(
            &serde_json::to_vec(&layout).map_err(|_| bad("layout JSON"))?,
        )?;
        save(&req.out.join("source-bound-layout.json"), &layout)?;
        let binding = json!({"kind":"host_source_bound_dxf_nominal_component_draft","source_evidence":{"inventory_receipts":inventories,"source_collection_sha256":collection_pin,"components":semantic,"registration_nominal":true}});
        let native = crate::reference_runner::run_agent_draft(
            &plan,
            &binding,
            &req.native,
            &req.native_sha256,
            &req.out.join("native"),
        )?;
        let checkpoint = req.out.join("native/document/master.checkpoint.json");
        let checkpoint_pin = crate::reference_runner::digest_file(&checkpoint, 128 * 1024 * 1024)?;
        if native["native_document"]["native_checkpoint_sha256"] != checkpoint_pin
            || native["actual_occurrence_bounds_checked"] != semantic.len()
            || native["native_document"]["native_graph_verified"] != true
        {
            return Err(bad("actual native component geometry binding differs"));
        }
        let cp: Value = serde_json::from_slice(
            &fs::read(&checkpoint).map_err(|_| bad("native checkpoint read"))?,
        )
        .map_err(|_| bad("native checkpoint JSON"))?;
        let cursor = cp["cursor"]
            .as_u64()
            .ok_or_else(|| bad("native checkpoint cursor"))? as usize;
        let graph = cp["edits"]
            .as_array()
            .and_then(|e| e.get(..cursor))
            .and_then(|e| {
                e.iter()
                    .rev()
                    .find_map(|e| e.get("document").filter(|d| d.is_object()))
            })
            .ok_or_else(|| bad("actual native document graph absent"))?;
        let mut bound = Vec::new();
        for component in &semantic {
            let instance = graph["instances"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|i| i["name"] == component["native_instance_key"])
                .ok_or_else(|| bad("native instance binding missing"))?;
            let definition = graph["definitions"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|d| d["id"] == instance["definition"])
                .ok_or_else(|| bad("native definition binding missing"))?;
            let members = definition["members"]
                .as_array()
                .filter(|m| m.len() == 1)
                .ok_or_else(|| bad("native source component member count"))?;
            let object = graph["objects"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|o| o["id"] == members[0])
                .ok_or_else(|| bad("actual body object absent"))?;
            let entity = &object["geometry"]["entity"];
            if entity["kind"] != "body" {
                return Err(bad("native source component is not body"));
            }
            let archive: Value = serde_json::from_str(
                entity["archive"]
                    .as_str()
                    .ok_or_else(|| bad("native archive missing"))?,
            )
            .map_err(|_| bad("native archive JSON"))?;
            if archive["schema"] != "tomo.brep/2" {
                return Err(bad("native closed body archive missing"));
            }
            let mut c = component.clone();
            c["native_occurrences"] = json!([{"source_body_id":archive["id"],"object_id":object["id"],"instance_path":[instance["id"]],"definition_id":definition["id"],"metre_transform":instance["metre_transform"]}]);
            c["native_binding_verified"] = json!(true);
            bound.push(c);
        }
        result["accepted_component_candidates"] = json!(bound);
        result["native_checkpoint_sha256"] = json!(checkpoint_pin);
        result["native_geometry_written"] = native["actual_geometry_generated"].clone();
        result["native_result"] = native;
    }
    save(&req.out.join("component-draft.json"), &result)?;
    Ok(result)
}
