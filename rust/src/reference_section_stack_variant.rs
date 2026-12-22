//! Replace only the prior uniform-floor concept in a new isolated draft with
//! a source-cycle layout. Keep outer facade/structure/roof, preserve the
//! unmeasured service interval and explicitly label longitudinal continuity a
//! schematic spatial concept, not actual circulation/access.
use crate::{
    reference_floor_ordinals::review_acquired_floor_ordinals,
    reference_grid_concept_repair::prepare_grid_concept_repair,
    reference_session::plan_reference_session,
    reference_typical_section::prepare_typical_section,
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;
pub const MAX_INPUT: usize = 1024 * 1024;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    grid_concept_request: Value,
    typical_section_request: Value,
    ordinal_source_id: String,
    policy: String,
}
fn indices(rows: &[Value], role: &str, scheme: &str) -> Result<Vec<i64>> {
    let rows: Vec<_> = rows
        .iter()
        .filter(|v| v["role"] == role && v["scheme"] == scheme && v["rejection"].is_null())
        .collect();
    if rows.len() != 1 {
        return Err(bad("unique source ordinal statement required"));
    }
    let nums = rows[0]["indices"]
        .as_array()
        .ok_or_else(|| bad("ordinal values missing"))?;
    nums.iter()
        .map(|x| x["index"].as_i64().ok_or_else(|| bad("ordinal number")))
        .collect()
}
fn grouped(streets: &[i64], service: &[i64]) -> Result<(Vec<[i64; 3]>, Vec<[i64; 3]>)> {
    if service.len() != 2
        || service[1] != service[0] + 1
        || !service.iter().all(|k| streets.contains(k))
    {
        return Err(bad(
            "one explicit two-index special band needed; cannot map arbitrary scheme",
        ));
    }
    let lo = streets
        .iter()
        .filter(|k| **k < service[0])
        .map(|k| [k - 1, *k, k + 1])
        .collect::<Vec<_>>();
    let hi = streets
        .iter()
        .filter(|k| **k > service[1])
        .map(|k| [k - 1, *k, k + 1])
        .collect::<Vec<_>>();
    if lo.is_empty()
        || hi.is_empty()
        || lo[0][0] != 1
        || lo.last().unwrap()[2] != service[0] - 1
        || hi[0][0] != service[1] + 1
        || lo
            .windows(2)
            .chain(hi.windows(2))
            .any(|p| p[0][2] + 1 != p[1][0])
    {
        return Err(bad(
            "typical index groups do not support a two-anchor conceptual arrangement",
        ));
    }
    Ok((lo, hi))
}
pub fn prepare_section_stack_variant(
    bytes: &[u8],
    source_root: &Path,
    target: &Path,
    photo: &Path,
    section_root: &Path,
    diagram: &Path,
) -> Result<Value> {
    let v =
        strict_json_bounded(bytes, MAX_INPUT).map_err(|_| bad("strict section stack variant"))?;
    if !v.is_object() {
        return Err(bad("named section stack request"));
    }
    let r: Request = serde_json::from_value(v).map_err(|_| bad("section stack request fields"))?;
    if r.schema != "tomoai.reference-section-stack-variant/1"
        || r.policy != "two_anchor_source_scoped_ordinal_concept_only"
    {
        return Err(bad(
            "explicit two-anchor and ordinal mapping concept required",
        ));
    }
    let grid = prepare_grid_concept_repair(
        r.grid_concept_request.to_string().as_bytes(),
        source_root,
        target,
        photo,
    )?;
    let section = prepare_typical_section(
        r.typical_section_request.to_string().as_bytes(),
        section_root,
        diagram,
    )?;
    if section["state"] != "representative_section_concept_prepared" {
        return Err(bad("source report and diagram concept required"));
    }
    let ledger = &r.grid_concept_request["concept_request"]["artifact_ledger"];
    let ord = review_acquired_floor_ordinals(ledger.to_string().as_bytes(), source_root)?;
    let src = ord["sources"]
        .as_array()
        .and_then(|a| a.iter().find(|o| o["source_id"] == r.ordinal_source_id))
        .ok_or_else(|| bad("selected ordinal source absent"))?;
    let rows = src["rows"]
        .as_array()
        .ok_or_else(|| bad("source ordinal rows"))?;
    let street = indices(rows, "interior_street", "etage")?;
    let service = indices(rows, "mixed_service", "plancher")?;
    let (lo, hi) = grouped(&street, &service)?;
    let roof_indices = indices(rows, "roof_terrace", "plancher")?;
    if roof_indices.len() != 1 || roof_indices[0] != hi.last().unwrap()[2] + 1 {
        return Err(bad(
            "separate slab roof scheme does not support explicit conceptual ordinal alignment",
        ));
    }
    let mut session: Value = serde_json::from_str(
        grid["effective_session_json"]
            .as_str()
            .ok_or_else(|| bad("grid session absent"))?,
    )
    .map_err(|_| bad("grid session JSON"))?;
    let f = &mut session["evidence"]["frame"];
    let old_slabs = f["slab_elevations_mm"]
        .as_array()
        .ok_or_else(|| bad("prior slab list"))?
        .clone();
    if old_slabs.is_empty() {
        return Err(bad("prior uniform concept slabs missing"));
    }
    f["slab_elevations_mm"] = json!([]);
    let refs = f["claim_refs"]
        .as_array_mut()
        .ok_or_else(|| bad("frame claims"))?;
    refs.retain(|v| v != "assumed-uniform-slabs");
    refs.push(json!("reported-typical-design-cycle"));
    refs.push(json!("concept-ordinal-stack"));
    let claims = f["claims"]
        .as_array_mut()
        .ok_or_else(|| bad("frame claims list"))?;
    claims.retain(|v| v["id"] != "assumed-uniform-slabs");
    claims.push(json!({"id":"reported-typical-design-cycle","basis":"reported","reference":"verified primary-source analysis and diagram artifacts","statement":"Reported ideal modular design and three-level structural construction period, not the measured or as-built building."}));
    claims.push(json!({"id":"concept-ordinal-stack","basis":"explicit_concept_assumption","reference":"two-anchor source-scoped ordinal arrangement and estimated representative section ratios","statement":"The two ordinal schemes are mapped only for this concept, centered theoretical spine, continuous partial slab bands, no actual apartment, core or service layout. Unknown service interval left unmodeled."}));
    let des = &section["source_design"];
    let v = &des["vertical"];
    let get = |k: &str| {
        v[k]["value_mm"]
            .as_i64()
            .ok_or_else(|| bad("source cycle dimensions"))
    };
    let zones = section["protected_voids"]
        .as_array()
        .ok_or_else(|| bad("section template zones"))?;
    let z = |id: &str| {
        zones
            .iter()
            .find(|z| z["id"] == id)
            .ok_or_else(|| bad("section template zone absent"))
    };
    let l = z("left-double-level-clear-zone")?;
    let rr = z("right-double-level-clear-zone")?;
    let c = z("middle-street-clear-zone")?;
    f["section_stack"] = json!({"policy":"typical_three_level_axis_spine_concept_unknown_service_band",
        "period_mm":get("typical_three_level_period")?,"clear_mm":get("clear_height")?,"internal_mm":get("interior_floor_construction")?,"fire_mm":get("fire_floor_construction")?,
        "ideal_length_mm":des["horizontal"]["ideal_lattice_envelope_mm"][0],"ideal_depth_mm":des["horizontal"]["ideal_lattice_envelope_mm"][1],
        "lower_slab_start_mm":l["hi_mm"][1],"upper_slab_stop_mm":rr["lo_mm"][1],"corridor_edges_mm":[c["lo_mm"][1].clone(),c["hi_mm"][1].clone()],
        "corridor_partition_mm":r.typical_section_request["topology"]["corridor_partition_mm"],"lower_cycles":lo.len(),"upper_cycles":hi.len()});
    let effective = session.to_string();
    let plan = plan_reference_session(effective.as_bytes())?;
    Ok(
        json!({"schema":"tomoai.reference-section-stack-variant-review/1","state":"two_anchor_section_stack_concept_prepared",
        "source_ordinal_groups_below":lo,"source_ordinal_groups_above":hi,"unresolved_service_indices":service,
        "scheme_relationship_only_explicit_concept":true,"old_uniform_slab_count":old_slabs.len(),
        "layout_report":plan["stage_reports"]["section_stack"],"component_count":plan["component_count"],
        "protected_facade_void_count":plan["protected_voids"].as_array().map_or(0,|x|x.len()),
        "protected_section_void_count":plan["protected_section_voids"].as_array().map_or(0,|x|x.len()),
        "effective_session_json":effective,"actual_geometry_generated":false,"actual_layout_certified":false,
        "unresolved_actual_stairs_core_and_service":true,"execution_authorized":false,"actual_network_calls":0,"actual_model_calls":0}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concept_groups_require_gap_and_full_adjacent_regular_triplets() {
        let (a, b) = grouped(&[2, 5, 7, 8, 10, 13, 16], &[7, 8]).unwrap();
        assert_eq!(a, vec![[1, 2, 3], [4, 5, 6]]);
        assert_eq!(b, vec![[9, 10, 11], [12, 13, 14], [15, 16, 17]]);
        assert!(grouped(&[2, 6, 7, 8, 10, 13, 16], &[7, 8]).is_err());
    }
}
