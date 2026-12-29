use crate::{
    component_layout_analytic::prepare_analytic_component_layout,
    reference_runner::{digest_file, run_agent_draft},
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
type B = [[i64; 3]; 2];
fn bad(m: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, m)
}
fn read(p: &Path, s: &str) -> Result<Value> {
    if digest_file(p, 128 * 1024 * 1024)? != s {
        return Err(bad("wall source pin differs"));
    }
    serde_json::from_slice(&fs::read(p).map_err(|_| bad("wall source read"))?)
        .map_err(|_| bad("wall source JSON"))
}
fn save(p: &Path, v: &Value) -> Result<()> {
    fs::write(
        p,
        serde_json::to_vec(v).map_err(|_| bad("wall output encoding"))?,
    )
    .map_err(|_| bad("wall output write"))
}
fn arr(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
fn strv(v: &Value) -> Result<&str> {
    v.as_str().ok_or_else(|| bad("wall source string"))
}
fn boxes(c: &Value) -> Vec<B> {
    arr(&c["actual_material_boxes_mm"])
        .filter_map(|x| serde_json::from_value(x.clone()).ok())
        .collect()
}
fn size(b: B) -> [i64; 3] {
    std::array::from_fn(|i| b[1][i] - b[0][i])
}
fn positive(b: B) -> bool {
    size(b).iter().all(|n| *n > 0)
}
fn intersects(a: B, b: B) -> bool {
    (0..3).all(|i| a[0][i].max(b[0][i]) < a[1][i].min(b[1][i]))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    prior_receipt: PathBuf,
    prior_receipt_sha256: String,
    native: PathBuf,
    native_sha256: String,
    out: PathBuf,
}
pub fn run_wall_request(raw: &[u8]) -> Result<Value> {
    let req: Request = serde_json::from_slice(raw).map_err(|_| bad("wall host request"))?;
    if req.schema != "tomoai.dxf-source-wall-hosts-request/1"
        || digest_file(&req.native, 256 * 1024 * 1024)? != req.native_sha256
    {
        return Err(bad("wall carrier"));
    }
    let prior = read(&req.prior_receipt, &req.prior_receipt_sha256)?;
    if prior["schema"] != "tomoai.dxf-progressive-component-draft/1"
        || prior["native_graph_verified"] != true
    {
        return Err(bad("wall prior graph"));
    }
    let cp = read(
        Path::new(strv(&prior["native_checkpoint_path"])?),
        strv(&prior["native_checkpoint_sha256"])?,
    )?;
    let graph = cp["edits"]
        .as_array()
        .and_then(|a| {
            a.iter()
                .rev()
                .find_map(|e| e.get("document").filter(|d| d.is_object()))
        })
        .ok_or_else(|| bad("wall graph"))?;
    let retired: BTreeSet<_> = arr(&prior["retired_components"])
        .filter_map(|r| r["component_id"].as_str())
        .collect();
    let mut all = Vec::<Value>::new();
    for s in arr(&prior["stages"]) {
        let d = read(
            Path::new(strv(&s["component_draft_path"])?),
            strv(&s["component_draft_sha256"])?,
        )?;
        for c in arr(&d["accepted_component_candidates"]) {
            if retired.contains(strv(&c["component_id"])?) {
                continue;
            }
            if c["native_binding_verified"] != true
                || arr(&c["native_occurrences"]).any(|o| {
                    !arr(&graph["instances"]).any(|i| {
                        i["id"] == o["instance_path"][0]
                            && i["metre_transform"] == o["metre_transform"]
                    })
                })
            {
                return Err(bad("wall prior instance binding"));
            }
            all.push(c.clone());
        }
    }
    let mut walls = Vec::new();
    for (i, c) in all.iter().enumerate() {
        if c["class"] == "wall" {
            for (j, b) in boxes(c).into_iter().enumerate() {
                walls.push((i, j, b))
            }
        }
    }
    let mut chosen = BTreeSet::<usize>::new();
    let mut rows = vec![];
    let mut families = vec![];
    let mut prototypes = vec![];
    let mut instances = vec![];
    let mut lineage = vec![];
    let mut potential = vec![];
    let mut groups = BTreeMap::new();
    let mut additions = Vec::<B>::new();
    for f in &all {
        if !(f["class"] == "door" || f["class"] == "window")
            || f["actual_opening_footprint_basis"] != "actual_source_wall_jamb_pair"
        {
            continue;
        }
        let Ok(open) = serde_json::from_value::<B>(f["rough_opening_world_bounds_mm"].clone())
        else {
            continue;
        };
        if !positive(open) {
            continue;
        }
        let ax = if size(open)[0] >= size(open)[1] { 0 } else { 1 };
        let tr = 1 - ax;
        let side = |b: B| {
            b[0][tr] == open[0][tr]
                && b[1][tr] == open[1][tr]
                && b[0][2] <= open[0][2]
                && b[1][2] > open[1][2]
        };
        let left: Vec<_> = walls
            .iter()
            .filter(|(_, _, b)| b[1][ax] == open[0][ax] && side(*b))
            .collect();
        let right: Vec<_> = walls
            .iter()
            .filter(|(_, _, b)| b[0][ax] == open[1][ax] && side(*b))
            .collect();
        if left.len() != 1 || right.len() != 1 {
            continue;
        }
        let (li, lj, l) = *left[0];
        let (ri, rj, r) = *right[0];
        if chosen.contains(&li)
            || chosen.contains(&ri)
            || l[0][2] != r[0][2]
            || l[1][2] != r[1][2]
            || all[li]["level_group"] != all[ri]["level_group"]
            || all[li]["level_group"] != f["level_group"]
        {
            continue;
        }
        if (f["class"] == "door" && open[0][2] != l[0][2])
            || (f["class"] == "window" && open[0][2] <= l[0][2])
        {
            continue;
        }
        let mut gross = l;
        gross[1][ax] = r[1][ax];
        let mut head = open;
        head[0][2] = open[1][2];
        head[1][2] = l[1][2];
        let mut sill = open;
        sill[1][2] = open[0][2];
        sill[0][2] = l[0][2];
        let extra: Vec<_> = [head, sill].into_iter().filter(|b| positive(*b)).collect();
        // New wall material must not intrude any existing material; receiving units may already
        // overlap old wall sides, but do not introduce a new unproved intersection.
        if extra.iter().any(|b| {
            all.iter()
                .any(|c| boxes(c).iter().any(|p| intersects(*b, *p)))
                || additions.iter().any(|p| intersects(*b, *p))
        }) {
            continue;
        }
        additions.extend(extra.iter().copied());
        chosen.insert(li);
        chosen.insert(ri);
        let n = families.len() + 1;
        // Native seed identity includes the prototype key, not the building key.
        // Bind every host stage to its verified predecessor receipt so independently
        // corrected layers do not recycle historical body identities.
        let key = format!("h{}-{n}", &req.prior_receipt_sha256[..10]);
        let inst = format!("host-occ-{n}");
        let group = format!("wall-replacement-level-{}", groups.len() + 1);
        let g = groups
            .entry(format!(
                "{}:{}",
                strv(&f["level_group"])?,
                f["nominal_level_elevation_mm"]
            ))
            .or_insert((group, f["nominal_level_elevation_mm"].clone()))
            .0
            .clone();
        let oldids = vec![
            all[li]["component_id"].clone(),
            all[ri]["component_id"].clone(),
        ];
        let id = crate::agent_loop::hash(
            &serde_json::to_vec(&json!([
                "native-wall-host",
                oldids,
                f["component_id"],
                gross,
                open
            ]))
            .unwrap(),
        );
        families.push(json!({"family_id":"straight_wall_openings/1","key":key,"span_axis":if ax==0{"positive_x"}else{"positive_y"},"length_mm":size(gross)[ax],"thickness_mm":size(gross)[tr],"height_mm":size(gross)[2],"material":"nominal","openings":[{"key":"rough","kind":f["class"],"offset_mm":open[0][ax]-gross[0][ax],"bottom_mm":open[0][2]-gross[0][2],"width_mm":size(open)[ax],"height_mm":size(open)[2]}],"occurrences":[{"key":inst,"group":g,"origin_mm":gross[0]}]}));
        let mut material = vec![l, r];
        material.extend(extra.clone());
        let mut refs: Vec<Value> = arr(&all[li]["source_segment_references"])
            .cloned()
            .collect();
        refs.extend(arr(&all[ri]["source_segment_references"]).cloned());
        refs.extend(arr(&f["actual_wall_jamb_references"]).cloned());
        rows.push(json!({"component_id":id,"class":"wall","source_id":all[li]["source_id"],"source_scope_id":all[li]["source_scope_id"],"source_segment_references":refs,"geometry_basis":"actual_source_jamb_and_adjacent_native_wall_material_continuous_host","native_instance_key":inst,"native_prototype_key":key,"nominal_world_bounds_mm":gross,"actual_material_boxes_mm":material,"material_partition_scope":"verified_native_continuous_wall_material_cells","native_part_count":1,"level_group":g,"nominal_level_elevation_mm":f["nominal_level_elevation_mm"],"vertical_dimension_basis":"actual_adjacent_source_wall_span","semantic_verified":false,"ifc_geometry_profile":"planar_facets"}));
        potential.push(json!({"host_component_id":id,"filling_component_id":f["component_id"],"opening_id":crate::agent_loop::hash(&serde_json::to_vec(&json!(["rough",id,open])).unwrap()),"rough_opening_mm":{"origin_mm":open[0],"size_mm":size(open)},"source_references":f["actual_wall_jamb_references"],"occurrence_key":inst}));
        let distinct: BTreeSet<_> = [li, ri].into_iter().collect();
        for i in distinct {
            let original = &all[i];
            let remaining: Vec<_> = boxes(original)
                .into_iter()
                .enumerate()
                .filter(|(j, _)| !((i == li && *j == lj) || (i == ri && *j == rj)))
                .collect();
            let mut remainders = Vec::new();
            if !remaining.is_empty() {
                let mut envelope = remaining[0].1;
                for (_, b) in &remaining {
                    for ax in 0..3 {
                        envelope[0][ax] = envelope[0][ax].min(b[0][ax]);
                        envelope[1][ax] = envelope[1][ax].max(b[1][ax]);
                    }
                }
                let p = format!("r{}-{}", &req.prior_receipt_sha256[..10], rows.len());
                let rid = crate::agent_loop::hash(
                    &serde_json::to_vec(&json!([
                        "wall-remainder",
                        original["component_id"],
                        remaining
                    ]))
                    .unwrap(),
                );
                let parts:Vec<_>=remaining.iter().map(|(j,b)|json!({"key":format!("wall-{j}"),"role":"wall","material":"nominal","shape":{"kind":"planar_plate_prism","origin_mm":std::array::from_fn::<_,3,_>(|ax|b[0][ax]-envelope[0][ax]),"profile":{"outer_mm":[[0,0],[size(*b)[0],0],[size(*b)[0],size(*b)[1]],[0,size(*b)[1]]],"holes_mm":[]},"depth_mm":size(*b)[2]},"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Retained exact source wall material partition."})).collect();
                prototypes.push(
                    json!({"key":p,"extent_mm":size(envelope),"parts":parts,"protected_voids":[]}),
                );
                instances.push(json!({"key":p,"prototype":p,"group":g,"origin_mm":envelope[0]}));
                rows.push(json!({"component_id":rid,"class":"wall","source_id":original["source_id"],"source_scope_id":original["source_scope_id"],"source_segment_references":original["source_segment_references"],"geometry_basis":"retained_source_wall_material_partition","native_instance_key":p,"native_prototype_key":p,"nominal_world_bounds_mm":envelope,"actual_material_boxes_mm":remaining.iter().map(|(_,b)|b).collect::<Vec<_>>(),"native_part_count":remaining.len(),"level_group":g,"nominal_level_elevation_mm":f["nominal_level_elevation_mm"],"vertical_dimension_basis":original["vertical_dimension_basis"],"semantic_verified":false,"ifc_geometry_profile":"planar_facets"}));
                remainders.extend(
                    remaining.iter().map(
                        |(j, b)| json!({"component_id":rid,"original_box_index":j,"box_mm":b}),
                    ),
                );
            }
            let host_indices: Vec<_> = [(li, lj, l), (ri, rj, r)]
                .into_iter()
                .filter(|(oi, _, _)| *oi == i)
                .map(|(_, j, b)| json!({"original_box_index":j,"box_mm":b}))
                .collect();
            lineage.push(json!({"old_component_id":original["component_id"],"new_host_component_id":id,"host_original_cells":host_indices,"retained_remainders":remainders,"source_jamb_references":f["actual_wall_jamb_references"],"original_native_occurrences":original["native_occurrences"]}));
        }
    }
    fs::create_dir(&req.out).map_err(|_| bad("fresh wall host output"))?;
    let namespace = crate::agent_loop::hash(&serde_json::to_vec(&lineage).unwrap());
    let source_collection_path = req.out.join("source-wall-lineage.json");
    save(
        &source_collection_path,
        &json!({"prior_receipt":req.prior_receipt,"prior_receipt_sha256":req.prior_receipt_sha256,"lineage":lineage,"new_material_cells":additions}),
    )?;
    let collection_pin = digest_file(&source_collection_path, 128 * 1024 * 1024)?;
    let mut result = json!({"schema":"tomoai.dxf-component-draft/1","source_collection_sha256":collection_pin,"source_collection":"source-wall-lineage.json","prior_progressive_receipt_sha256":req.prior_receipt_sha256,"prior_native_checkpoint_sha256":prior["native_checkpoint_sha256"],"wall_replacement_lineage":lineage,"source_inventories":[],"level_elevations_mm":groups.values().map(|(g,z)|json!({"level_group":g,"elevation_mm":z,"basis":"retained_nominal_source_group"})).collect::<Vec<_>>(),"accepted_component_candidates":rows,"unresolved_component_candidates":[],"planned_unique_definitions":families.len()+prototypes.len(),"planned_logical_instances":rows.len(),"planned_native_material_parts":rows.iter().map(|r|r["native_part_count"].as_u64().unwrap_or(0)).sum::<u64>(),"native_geometry_written":false,"physical_registration_verified":false,"measurement_verified":false,"provider_calls":0});
    save(
        &req.out.join("source-wall-lineage.json"),
        &json!({"prior_receipt":req.prior_receipt,"prior_receipt_sha256":req.prior_receipt_sha256,"lineage":lineage,"new_material_cells":additions}),
    )?;
    if families.is_empty() {
        save(&req.out.join("component-draft.json"), &result)?;
        return Ok(result);
    }
    let layout = json!({"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":format!("wh-{}",&namespace[..10]),"evidence":{"kind":"explicit_concept"},"materials":[{"key":"nominal","rgb":[210,210,210]}],"prototypes":prototypes,"instances":instances,"wall_opening_families":families});
    save(&req.out.join("source-bound-layout.json"), &layout)?;
    let plan = prepare_analytic_component_layout(&serde_json::to_vec(&layout).unwrap())?;
    let binding = json!({"kind":"host_source_bound_wall_repartition","source_evidence":{"prior_progressive_receipt_sha256":req.prior_receipt_sha256,"source_collection_sha256":collection_pin,"wall_lineage":lineage}});
    let native = run_agent_draft(
        &plan,
        &binding,
        &req.native,
        &req.native_sha256,
        &req.out.join("native"),
    )?;
    let path = req.out.join("native/document/master.checkpoint.json");
    let pin = digest_file(&path, 128 * 1024 * 1024)?;
    let cp = read(&path, &pin)?;
    let graph = cp["edits"]
        .as_array()
        .and_then(|a| {
            a.iter()
                .rev()
                .find_map(|e| e.get("document").filter(|d| d.is_object()))
        })
        .ok_or_else(|| bad("new native wall graph"))?;
    if native["native_document"]["native_graph_verified"] != true
        || native["native_document"]["native_checkpoint_sha256"] != pin
        || native["actual_occurrence_bounds_checked"]
            != rows
                .iter()
                .map(|r| r["native_part_count"].as_u64().unwrap_or(0))
                .sum::<u64>()
    {
        return Err(bad("new native wall verification"));
    }
    for c in &mut rows {
        let i = arr(&graph["instances"])
            .find(|i| i["name"] == c["native_instance_key"])
            .ok_or_else(|| bad("new wall root"))?;
        let d = arr(&graph["definitions"])
            .find(|d| d["id"] == i["definition"])
            .ok_or_else(|| bad("new wall definition"))?;
        let mut occ = vec![];
        for m in arr(&d["members"]) {
            let o = arr(&graph["objects"])
                .find(|o| o["id"] == *m)
                .ok_or_else(|| bad("new wall object"))?;
            let e = &o["geometry"]["entity"];
            let a: Value =
                serde_json::from_str(strv(&e["archive"])?).map_err(|_| bad("new wall archive"))?;
            if a["schema"] != "tomo.brep/2" || e["kind"] != "body" {
                return Err(bad("new wall is not native body"));
            }
            occ.push(json!({"source_body_id":a["id"],"object_id":o["id"],"instance_path":[i["id"]],"definition_id":d["id"],"metre_transform":i["metre_transform"],"logical_part_role":"material_part"}));
        }
        if occ.len() as u64 != c["native_part_count"].as_u64().unwrap_or(0) {
            return Err(bad("new wall material part count"));
        }
        c["native_occurrences"] = json!(occ);
        c["native_binding_verified"] = json!(true);
    }
    for p in &mut potential {
        let r = arr(&native["straight_wall_opening_family_proof"]["native_relations"])
            .find(|r| r["occurrence_key"] == p["occurrence_key"])
            .ok_or_else(|| bad("native wall aperture proof"))?;
        let o = arr(&r["rough_openings"])
            .find(|o| {
                o["rough_opening_mm"] == p["rough_opening_mm"]
                    && o["native_wall_material_intrusion"] == false
            })
            .ok_or_else(|| bad("actual wall rough opening differs"))?;
        p["native_host_binding_verified"] = json!(true);
        p["native_aperture_proof"] = o.clone();
    }
    result["accepted_component_candidates"] = json!(rows);
    result["accepted_opening_bindings"] = json!(potential);
    result["native_checkpoint_sha256"] = json!(pin);
    result["native_geometry_written"] = native["actual_geometry_generated"].clone();
    result["native_result"] = native;
    save(&req.out.join("component-draft.json"), &result)?;
    Ok(result)
}
