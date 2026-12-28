//! Trusted floor-stage registration. Model dimensions remain adjustable
//! assumptions; only integer instance origins are translated before the exact
//! MCP compiler. Raw source observations are retained unchanged.
use crate::types::{ErrorCode, Fault, Result};
use serde_json::{json, Value};
fn invalid(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn hash(v: &Value) -> String {
    crate::agent_loop::hash(&serde_json::to_vec(v).expect("JSON value"))
}
pub(crate) fn local_mode(scope: &Value) -> bool {
    scope["coordinate_mode"] == "floor_local_mm"
}
fn source_frame_valid(r: &Value) -> bool {
    serde_json::from_value::<[f64; 2]>(r["source_anchor_xy"].clone())
        .is_ok_and(|p| p.iter().all(|x| x.is_finite()))
        && r["rotation_degrees"].as_f64().is_some_and(f64::is_finite)
        && r["mm_per_source_unit"]
            .as_f64()
            .is_some_and(|x| x.is_finite() && x > 0.)
}
pub(crate) fn valid_scope(scope: &Value) -> bool {
    if !local_mode(scope) {
        return scope["coordinate_mode"].is_null() || scope["coordinate_mode"] == "world_mm";
    }
    let r = &scope["registration"];
    serde_json::from_value::<[i64; 2]>(r["world_anchor_xy_mm"].clone()).is_ok()
        && (source_frame_valid(r) || scope["execution_basis"] == "adjustable_assumption")
        && scope["elevation_mm"].is_i64()
        && scope["group"].is_string()
}
pub(crate) fn stage_instances_match(scope: &Value, args: &Value) -> bool {
    let mut found = 0usize;
    let correct =
        |r: &Value| r["group"] == scope["group"] && r["origin_mm"][2] == scope["elevation_mm"];
    let Some(rows) = args["instances"].as_array() else {
        return false;
    };
    found += rows.len();
    if !rows.iter().all(correct) {
        return false;
    }
    for field in [
        "stair_plate_families",
        "switchback_stair_families",
        "wall_opening_families",
        "hosted_door_families",
        "curtain_wall_families",
        "railing_families",
    ] {
        if let Some(families) = args[field].as_array() {
            for f in families {
                let Some(rows) = f["occurrences"].as_array() else {
                    return false;
                };
                found += rows.len();
                if !rows.iter().all(correct) {
                    return false;
                }
            }
        }
    }
    found > 0
}
pub(crate) fn translate(scope: &Value, args: &mut Value) -> Result<Value> {
    if !local_mode(scope) || !valid_scope(scope) {
        return Err(invalid("explicit registered floor-local scope required"));
    }
    let anchor: [i64; 2] =
        serde_json::from_value(scope["registration"]["world_anchor_xy_mm"].clone())
            .map_err(|_| invalid("world anchor requires integer mm"))?;
    let elevation = scope["elevation_mm"]
        .as_i64()
        .ok_or_else(|| invalid("nominal floor elevation required"))?;
    let raw_sha = hash(args);
    let mut proposed = args.clone();
    let mut mappings = Vec::new();
    fn register_rows(
        rows: &mut [Value],
        scope: &Value,
        anchor: [i64; 2],
        elevation: i64,
        mappings: &mut Vec<Value>,
    ) -> Result<()> {
        for row in rows {
            // The host, not a model-authored display label, owns this isolated
            // current-floor transaction. Semantic subgroups are retained in
            // the receipt and folded into that one native floor Group.
            let declared_group = row["group"].clone();
            if declared_group != scope["group"]
                && scope["other_floor_group_keys"]
                    .as_array()
                    .is_some_and(|keys| keys.iter().any(|k| *k == declared_group))
            {
                return Err(invalid(
                    "floor-local instance names another actual scheduled floor Group",
                ));
            }
            if !declared_group.is_string() && !declared_group.is_null() {
                return Err(invalid(
                    "floor-local instance group label must be text or omitted",
                ));
            }
            let local: [i64; 3] = serde_json::from_value(row["origin_mm"].clone())
                .map_err(|_| invalid("floor-local instance origin requires integer mm"))?;
            if local[2] != 0 {
                return Err(invalid(
                    "floor-local instance Z must be 0; host supplies nominal elevation",
                ));
            }
            let world = [
                anchor[0]
                    .checked_add(local[0])
                    .ok_or_else(|| invalid("registered X overflow"))?,
                anchor[1]
                    .checked_add(local[1])
                    .ok_or_else(|| invalid("registered Y overflow"))?,
                elevation,
            ];
            mappings.push(
                json!({"instance":row["key"],"local_origin_mm":local,"world_origin_mm":world,"declared_semantic_group":declared_group,"host_floor_group":scope["group"],"group_label_normalized":declared_group!=scope["group"]}),
            );
            row["origin_mm"] = json!(world);
            row["group"] = scope["group"].clone();
        }
        Ok(())
    }
    let instances = proposed["instances"]
        .as_array_mut()
        .ok_or_else(|| invalid("floor-stage instances array required"))?;
    register_rows(instances, scope, anchor, elevation, &mut mappings)?;
    for field in [
        "stair_plate_families",
        "switchback_stair_families",
        "wall_opening_families",
        "hosted_door_families",
        "curtain_wall_families",
        "railing_families",
    ] {
        if let Some(families) = proposed.get_mut(field).and_then(Value::as_array_mut) {
            for family in families {
                let occurrences = family["occurrences"]
                    .as_array_mut()
                    .ok_or_else(|| invalid("stair family occurrences required"))?;
                register_rows(occurrences, scope, anchor, elevation, &mut mappings)?;
            }
        }
    }
    if mappings.is_empty() {
        return Err(invalid("floor-stage instances required"));
    }
    // Explicit top-level clear shapes are authored in the same floor-local frame.
    if let Some(voids) = proposed
        .get_mut("world_protected_voids")
        .and_then(Value::as_array_mut)
    {
        for v in voids {
            let shape = serde_json::from_value(v.clone())
                .map_err(|_| invalid("floor local protected analytic shape"))?;
            *v = json!(crate::component_layout_analytic::translate_shape(
                shape,
                [anchor[0], anchor[1], elevation]
            )?);
        }
    }
    let transformed_sha = hash(&proposed);
    *args = proposed;
    Ok(
        json!({"schema":"tomoai.registered-floor-arguments/1","source_sha256":scope["source_sha256"],"level_id":scope["level_id"],"group":scope["group"],"nominal_elevation_mm":elevation,"world_anchor_xy_mm":anchor,"registration_sha256":hash(&scope["registration"]),"execution_basis":scope["execution_basis"],"source_mapping_available":source_frame_valid(&scope["registration"]),"local_arguments_sha256":raw_sha,"world_arguments_sha256":transformed_sha,"instance_origins":mappings,"group_ownership_policy":"one_host_floor_group_preserve_authored_semantic_labels_in_receipt","native_subgroups_created":false,"prototype_geometry_changed":false,"geometry_rounding_performed":false,"measurement_verified":false,"shared_physical_point_verified":false}),
    )
}
fn contains(region: &Value, query: &Value) -> bool {
    let (Ok(a), Ok(b)) = (
        serde_json::from_value::<[f64; 4]>(region.clone()),
        serde_json::from_value::<[f64; 4]>(query.clone()),
    ) else {
        return false;
    };
    a.iter().chain(b.iter()).all(|n| n.is_finite())
        && b[0] >= a[0]
        && b[1] >= a[1]
        && b[2] <= a[2]
        && b[3] <= a[3]
}
fn transform(scope: &Value, p: [f64; 2]) -> Option<[f64; 2]> {
    let r = &scope["registration"];
    let anchor: [f64; 2] = serde_json::from_value(r["source_anchor_xy"].clone()).ok()?;
    let scale = r["mm_per_source_unit"].as_f64()?;
    let angle = r["rotation_degrees"].as_f64()?;
    let (sin, cos) = match angle.rem_euclid(360.) {
        0. => (0., 1.),
        90. => (1., 0.),
        180. => (0., -1.),
        270. => (-1., 0.),
        a => a.to_radians().sin_cos(),
    };
    let x = p[0] - anchor[0];
    let y = p[1] - anchor[1];
    let out = [scale * (cos * x - sin * y), scale * (sin * x + cos * y)];
    out.iter().all(|x| x.is_finite()).then_some(out)
}
fn world_point(raw: &Value, factors: Option<&Value>) -> Option<[f64; 2]> {
    let mut p: [f64; 3] = serde_json::from_value(raw.clone()).ok()?;
    if let Some(f) = factors {
        for row in f.as_array()?.iter().rev() {
            let m: [[f64; 4]; 3] = serde_json::from_value(row["local_to_parent"].clone()).ok()?;
            p = m.map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3]);
        }
    }
    [p[0], p[1]]
        .iter()
        .all(|x| x.is_finite())
        .then_some([p[0], p[1]])
}
/// Added only to the model-visible observation, never to the original local
/// MCP result or row hash. Region must lie in the selected plan crop.
pub(crate) fn project_observation(scope: &Value, result: &Value) -> Option<Value> {
    if !local_mode(scope)
        || !valid_scope(scope)
        || !source_frame_valid(&scope["registration"])
        || result["source_sha256"] != scope["source_sha256"]
        || !contains(&scope["plan_reference"]["region_xy"], &result["region_xy"])
    {
        return None;
    }
    let rows = result["rows"].as_array()?;
    let mut projected = Vec::new();
    let mut remaining = 256usize;
    for (index, row) in rows.iter().enumerate() {
        let (curve, factors) = if result["kind"] == "geometry" {
            (&row["row"]["curve"], None)
        } else if result["kind"] == "source_evidence" {
            (&row["source_local_curve"], Some(&row["insert_factors"]))
        } else {
            (&Value::Null, None)
        };
        let mut points = match curve["kind"].as_str() {
            Some("line") => vec![&curve["start"], &curve["end"]],
            Some("polyline") => curve["points"]
                .as_array()
                .map(|a| a.iter().collect())
                .unwrap_or_default(),
            Some("circle" | "arc") => vec![&curve["center"]],
            _ => vec![],
        };
        let annotation = row["decoded_annotation"]["source_world_anchor"]
            .as_array()
            .map(|_| &row["decoded_annotation"]["source_world_anchor"]);
        let is_annotation = annotation.is_some();
        if let Some(p) = annotation {
            points = vec![p];
        }
        let expected = points.len();
        if expected == 0 {
            continue;
        }
        let values = points
            .into_iter()
            .take(remaining)
            .filter_map(|p| world_point(p, if is_annotation { None } else { factors }))
            .filter_map(|p| transform(scope, p))
            .collect::<Vec<_>>();
        let taken = expected.min(remaining);
        remaining -= taken;
        projected.push(json!({"row_index":index+1,"coordinate_role":if is_annotation{"decoded_annotation_anchor"}else{"line_endpoints_polyline_vertices_or_curve_center"},"points_floor_local_mm":values,"all_requested_points_projected":values.len()==expected,"source_curve_radius_nominal_mm":curve["radius"].as_f64().and_then(|r|scope["registration"]["mm_per_source_unit"].as_f64().map(|s|r*s)).filter(|r|r.is_finite()&&factors.is_none()),"measurement_verified":false}));
        if remaining == 0 {
            break;
        }
    }
    Some(
        json!({"schema":"tomoai.registered-floor-source-observation/1","level_id":scope["level_id"],"source_sha256":scope["source_sha256"],"registration_sha256":hash(&scope["registration"]),"raw_observation_sha256":hash(result),"rows":projected,"rows_without_projection_count":rows.len().saturating_sub(projected.len()),"coordinate_formula":"nominal scale * R(rotation) * (raw source XY - chosen source anchor)","raw_source_retained":true,"measurement_verified":false,"shared_physical_point_verified":false}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn scope() -> Value {
        json!({"coordinate_mode":"floor_local_mm","source_sha256":"source","level_id":"upper","group":"floor-b","elevation_mm":3125,"plan_reference":{"region_xy":[0,0,100,100]},"registration":{"source_anchor_xy":[10,20],"world_anchor_xy_mm":[1500,-2500],"rotation_degrees":90,"mm_per_source_unit":2}})
    }
    #[test]
    fn registered_integer_origins_and_source_points() {
        let scope = scope();
        let mut a = json!({"prototypes":[{"key":"unchanged","parts":[1,2]}],"instances":[{"key":"one","group":"floor-b","origin_mm":[500,-250,0]}]});
        let raw = a.clone();
        let proof = translate(&scope, &mut a).unwrap();
        assert_eq!(a["prototypes"], raw["prototypes"]);
        assert_eq!(a["instances"][0]["origin_mm"], json!([2000, -2750, 3125]));
        assert_eq!(proof["local_arguments_sha256"], hash(&raw));
        assert_eq!(proof["world_arguments_sha256"], hash(&a));
        assert_eq!(proof["geometry_rounding_performed"], false);
        assert!(a.get("stair_plate_families").is_none());
        assert!(a.get("world_protected_voids").is_none());
        assert!(translate(&scope, &mut a).is_err());
        let mut other_scope = scope.clone();
        other_scope["other_floor_group_keys"] = json!(["floor-a"]);
        let mut wrong = raw.clone();
        wrong["instances"][0]["group"] = json!("floor-a");
        let before = wrong.clone();
        assert!(translate(&other_scope, &mut wrong).is_err());
        assert_eq!(wrong, before);
        let obs = json!({"source_sha256":"source","kind":"geometry","region_xy":[0,0,100,100],"rows":[{"row":{"curve":{"kind":"line","start":[11,20,0],"end":[10,22,0]}}}]});
        let projection = project_observation(&scope, &obs).unwrap();
        assert_eq!(
            projection["rows"][0]["points_floor_local_mm"],
            json!([[0.0, 2.0], [-4.0, 0.0]])
        );
        assert_eq!(projection["raw_observation_sha256"], hash(&obs));
        assert_eq!(projection["measurement_verified"], false);
    }
}
#[cfg(test)]
mod actual_retained_floor_group {
    use super::*;
    #[test]
    #[ignore = "Actual retained owner model reply and subsequent frame; no provider or native write"]
    fn actual_retained_floor_group_normalization() {
        let root =
            std::path::PathBuf::from(std::env::var_os("TOMOAI_FLOOR_GROUP_REPLAY_ROOT").unwrap());
        let read = |p: &std::path::Path| {
            serde_json::from_slice::<Value>(&std::fs::read(p).unwrap()).unwrap()
        };
        let reply = read(&root.join("000021.json"));
        let frame = read(&root.join("000022.json"));
        let raw: Value = serde_json::from_str(reply["data"]["reply"].as_str().unwrap()).unwrap();
        assert_eq!(raw["tool"], "component_layout");
        let f: Value = serde_json::from_str(frame["data"]["frame"].as_str().unwrap()).unwrap();
        let scope = &f["floor_stage_context"];
        let mut args = raw["arguments"].clone();
        let initial = args.clone();
        crate::component_layout::normalize_identifiers(&mut args).unwrap();
        let effective_local = args.clone();
        let proof = translate(scope, &mut args).unwrap();
        assert!(stage_instances_match(scope, &args));
        assert_eq!(args["prototypes"], effective_local["prototypes"]);
        assert_eq!(proof["prototype_geometry_changed"], false);
        let rows = proof["instance_origins"].as_array().unwrap();
        assert_eq!(rows.len(), initial["instances"].as_array().unwrap().len());
        assert!(rows.iter().all(
            |r| r["group_label_normalized"] == true && r["host_floor_group"] == scope["group"]
        ));
        let result =
            crate::component_layout::prepare_component_layout(&serde_json::to_vec(&args).unwrap());
        let outcome = match result {
            Ok(_) => json!({"state":"ordinary_layout_compiler_accepted"}),
            Err(e) => json!({"state":"ordinary_layout_compiler_rejected","fault":e}),
        };
        let p =
            std::path::PathBuf::from(std::env::var_os("TOMOAI_FLOOR_GROUP_REPLAY_PROOF").unwrap());
        let output = json!({"schema":"tomoai.local-actual-group-replay/1","actual_source_local_arguments_sha256":hash(&initial),"actual_origin_count":rows.len(),"normalized_group_count":rows.iter().filter(|v|v["group_label_normalized"]==true).count(),"distinct_declared_semantic_group_count":rows.iter().filter_map(|v|v["declared_semantic_group"].as_str()).collect::<std::collections::BTreeSet<_>>().len(),"group_registration":proof,"ordinary_compiler":outcome,"provider_calls":0,"geometry_written":false});
        std::fs::write(p, serde_json::to_vec(&output).unwrap()).unwrap();
    }
}
