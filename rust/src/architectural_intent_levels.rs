//! Per-level nominal design registration; no geometric or surveying authority.
use super::{clean, reference, Basis, Reference};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const MAX_LEVELS: usize = 256;
const MAX_LEVEL_REFS: usize = MAX_LEVELS;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Registration {
    anchor_id: String,
    #[serde(default)]
    source_anchor_xy: Option<[f64; 2]>,
    world_anchor_xy_mm: [i64; 2],
    #[serde(default)]
    rotation_degrees: Option<f64>,
    #[serde(default)]
    mm_per_source_unit: Option<f64>,
    basis: Basis,
    #[serde(default)]
    references: Vec<Value>,
    #[serde(default)]
    direction_landmark: Option<DirectionLandmark>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DirectionLandmark {
    source_point_xy: [f64; 2],
    expected_world_direction_xy: [f64; 2],
    #[serde(default)]
    references: Vec<Value>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Level {
    level_id: String,
    #[serde(default)]
    elevation_mm: Option<i64>,
    elevation_basis: Basis,
    #[serde(default)]
    elevation_references: Vec<Value>,
    #[serde(default)]
    plan_reference: Option<Value>,
    #[serde(default)]
    registration: Option<Registration>,
    #[serde(default)]
    group: Option<String>,
}
pub(super) fn schema(reference: Value) -> Value {
    json!({"type":"array","maxItems":MAX_LEVELS,"items":{"type":"object","additionalProperties":false,"required":["level_id","elevation_basis"],"properties":{"level_id":{"type":"string","maxLength":64},"elevation_mm":{"type":"integer","description":"Nominal design elevation, not survey"},"elevation_basis":{"enum":["source_referenced","inferred","adjustable_assumption","unknown"]},"elevation_references":{"type":"array","maxItems":MAX_LEVEL_REFS,"items":reference},"plan_reference":reference,"group":{"type":"string","description":"Actual layout instance group for this level"},"registration":{"type":"object","additionalProperties":false,"required":["anchor_id","world_anchor_xy_mm","basis"],"properties":{"anchor_id":{"type":"string","description":"Common model insertion datum across levels; use adjustable_assumption if the same physical source point cannot be established"},"source_anchor_xy":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"},"description":"Actual raw drawing point if identified; omit if unknown, do not invent coordinates"},"world_anchor_xy_mm":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer"}},"rotation_degrees":{"type":"number"},"mm_per_source_unit":{"type":"number","exclusiveMinimum":0},"basis":{"enum":["source_referenced","inferred","adjustable_assumption","unknown"]},"references":{"type":"array","maxItems":MAX_LEVEL_REFS,"items":reference},"direction_landmark":{"type":"object","additionalProperties":false,"required":["source_point_xy","expected_world_direction_xy"],"properties":{"source_point_xy":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}},"expected_world_direction_xy":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}},"references":{"type":"array","maxItems":MAX_LEVEL_REFS,"items":reference}}}}}}}})
}
fn finite_point(v: &Value, xy: [f64; 2]) -> bool {
    v.as_array().is_some_and(|p| {
        p.len() >= 2 && p[0].as_f64() == Some(xy[0]) && p[1].as_f64() == Some(xy[1])
    })
}
/// A real existing direct raw source endpoint/curve vertex is a stronger anchor
/// binding than merely lying inside a crop. Expanded transforms are not guessed;
/// unsupported row shapes remain region-only.
fn actual_point_match(refs: &[Value], obs: &[(u32, Value)], xy: [f64; 2]) -> bool {
    refs.iter().any(|r| {
        if r["kind"] != "cad_region" {
            return false;
        }
        let Some(id) = r["receipt_id"].as_u64() else {
            return false;
        };
        let Some(i) = r["row_index"].as_u64().and_then(|n| n.checked_sub(1)) else {
            return false;
        };
        let Some((_, actual)) = obs.iter().find(|(rid, _)| u64::from(*rid) == id) else {
            return false;
        };
        let Some(row) = actual["rows"]
            .as_array()
            .and_then(|rows| rows.get(i as usize))
        else {
            return false;
        };
        let (curve, transforms) = if actual["kind"] == "geometry" {
            (&row["row"]["curve"], None)
        } else if actual["kind"] == "source_evidence" && actual["evidence_kind"] == "curves" {
            (&row["source_local_curve"], Some(&row["insert_factors"]))
        } else {
            return false;
        };
        let point_match = |v: &Value| -> bool {
            if transforms.is_none() {
                return finite_point(v, xy);
            }
            let Ok(mut p) = serde_json::from_value::<[f64; 3]>(v.clone()) else {
                return false;
            };
            let Some(factors) = transforms.unwrap().as_array() else {
                return false;
            };
            // Native provenance is factorized root-to-leaf. Apply the leaf's
            // local-to-parent matrices in reverse to obtain raw source XY.
            for f in factors.iter().rev() {
                let Ok(m) = serde_json::from_value::<[[f64; 4]; 3]>(f["local_to_parent"].clone())
                else {
                    return false;
                };
                p = m.map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3]);
            }
            p[0] == xy[0] && p[1] == xy[1]
        };
        match curve["kind"].as_str() {
            Some("line") => point_match(&curve["start"]) || point_match(&curve["end"]),
            Some("polyline") => curve["points"]
                .as_array()
                .is_some_and(|pts| pts.iter().any(point_match)),
            Some("circle" | "arc") => point_match(&curve["center"]),
            _ => false,
        }
    })
}
fn region_contains(v: &Value, p: [f64; 2]) -> bool {
    let Ok(b) = serde_json::from_value::<[f64; 4]>(v.clone()) else {
        return false;
    };
    p.iter().all(|x| x.is_finite())
        && b.iter().all(|x| x.is_finite())
        && p[0] >= b[0]
        && p[0] <= b[2]
        && p[1] >= b[1]
        && p[1] <= b[3]
}
fn resolve_one(raw: &Value, binding: &Value, obs: &[(u32, Value)]) -> Option<Value> {
    let r: Reference = serde_json::from_value(raw.clone()).ok()?;
    reference(&r, binding, obs)
}
// The catalog is an actual returned page of native candidate identities, not
// an observed visual image or a measured drawing. Resolve it only for a level
// plan selection, never as numeric/anchor/subject evidence.
fn resolve_plan_reference(raw: &Value, binding: &Value, obs: &[(u32, Value)]) -> Option<Value> {
    if let Some(v) = resolve_one(raw, binding, obs) {
        return Some(v);
    }
    let Reference::CadRegion {
        receipt_id,
        row_index: Some(row_index),
    } = serde_json::from_value::<Reference>(raw.clone()).ok()?
    else {
        return None;
    };
    let cad = &binding["cad_drawing"];
    let source = cad["source_sha256"].as_str()?;
    let actual = &obs.iter().find(|(id, _)| *id == receipt_id)?.1;
    if actual["schema"] != "tomoai.dwg-reference-set-catalog/1"
        || actual["source_sha256"] != source
        || actual["manifest_sha256"] != cad["reference_set"]["manifest_sha256"]
    {
        return None;
    }
    let row = actual["sheets"]
        .as_array()?
        .get(row_index.checked_sub(1)?)?;
    let id = row["sheet_id"].as_str()?;
    let pin = row["native_png_sha256"].as_str()?;
    let b: [f64; 4] = serde_json::from_value(row["region_xy"].clone()).ok()?;
    if id.is_empty()
        || pin.len() != 64
        || !pin.bytes().all(|b| b.is_ascii_hexdigit())
        || !b.iter().all(|x| x.is_finite())
        || b[0] >= b[2]
        || b[1] >= b[3]
    {
        return None;
    }
    Some(
        json!({"kind":"reference_set_candidate","observation_kind":"catalog_candidate_not_visual","receipt_id":receipt_id,"row_index":row_index,"source_sha256":source,"manifest_sha256":actual["manifest_sha256"],"sheet_id":id,"native_png_sha256":pin,"region_xy":row["region_xy"],"observation_sha256":crate::agent_loop::hash(&serde_json::to_vec(actual).ok()?),"title_coherence_state":row["title_coherence_state"],"role_candidates":row["role_candidates"],"level_candidates":row["level_candidates"],"identity_bound":true,"visual_delivery_verified":false,"role_verified":false,"measurement_verified":false}),
    )
}
fn resolve_refs(raw: &[Value], binding: &Value, obs: &[(u32, Value)]) -> Vec<Value> {
    raw.iter()
        .take(MAX_LEVEL_REFS)
        .filter_map(|v| resolve_one(v, binding, obs))
        .collect()
}
fn reference_coverage(raw: usize, resolved: usize) -> Value {
    json!({"declared":raw,"resolved":resolved,"not_checked":raw.saturating_sub(MAX_LEVEL_REFS),
        "invalid":raw.min(MAX_LEVEL_REFS).saturating_sub(resolved),
        "state":if resolved==0{"none"}else if resolved==raw{"complete"}else{"partial"}})
}
fn direction_advisory(
    r: &Registration,
    anchor_matched: bool,
    plan: Option<&Value>,
    binding: &Value,
    obs: &[(u32, Value)],
) -> Value {
    let mut out = json!({"state":"unknown","orientation_verified":false,"shared_physical_direction_verified":false,"measurement_verified":false});
    let Some(landmark) = &r.direction_landmark else {
        return out;
    };
    let refs = resolve_refs(&landmark.references, binding, obs);
    let within = plan.is_some_and(|p| region_contains(&p["region_xy"], landmark.source_point_xy));
    let matched =
        within && !refs.is_empty() && actual_point_match(&refs, obs, landmark.source_point_xy);
    out["source_point_xy"] = json!(landmark.source_point_xy);
    out["expected_world_direction_xy"] = json!(landmark.expected_world_direction_xy);
    out["reference_coverage"] = reference_coverage(landmark.references.len(), refs.len());
    out["reference_integrity_verified"] =
        json!(!refs.is_empty() && refs.len() == landmark.references.len());
    out["references"] = json!(refs);
    out["native_second_point_matched"] = json!(matched);
    if !anchor_matched || !matched {
        return out;
    }
    let (Some(source_anchor), Some(rotation)) = (r.source_anchor_xy, r.rotation_degrees) else {
        return out;
    };
    let dx = landmark.source_point_xy[0] - source_anchor[0];
    let dy = landmark.source_point_xy[1] - source_anchor[1];
    let norm = dx.hypot(dy);
    let expected = landmark.expected_world_direction_xy;
    let en = expected[0].hypot(expected[1]);
    if !norm.is_finite() || norm <= 0. || !en.is_finite() || en <= 0. {
        return out;
    }
    let (sin, cos) = match rotation.rem_euclid(360.) {
        0. => (0., 1.),
        90. => (1., 0.),
        180. => (0., -1.),
        270. => (-1., 0.),
        a => a.to_radians().sin_cos(),
    };
    let p = [
        cos * dx / norm - sin * dy / norm,
        sin * dx / norm + cos * dy / norm,
    ];
    let q = [expected[0] / en, expected[1] / en];
    let dot = p[0] * q[0] + p[1] * q[1];
    let cross = p[0] * q[1] - p[1] * q[0];
    let angle = cross.abs().atan2(dot).to_degrees();
    if !angle.is_finite() {
        return out;
    }
    out["nominal_direction_angle_difference_degrees"] = json!(angle);
    out["state"] = json!(if dot <= 0. {
        "nominal_direction_conflict"
    } else if angle <= 1e-9 {
        "nominal_direction_aligned"
    } else {
        "nominal_direction_offset"
    });
    out
}
fn effective(b: Basis, refs_valid: bool, has_value: bool) -> Basis {
    if !has_value {
        return Basis::Unknown;
    }
    match b {
        Basis::SourceReferenced if !refs_valid => Basis::Unknown,
        Basis::Inferred if !refs_valid => Basis::AdjustableAssumption,
        x => x,
    }
}
fn native_key(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn canonical_key(prefix: &str, label: &str, max: usize) -> String {
    if native_key(label, max) {
        label.to_owned()
    } else {
        format!(
            "{prefix}-{}",
            &crate::agent_loop::hash(label.as_bytes())[..8]
        )
    }
}
pub(super) fn build(
    raw: Vec<Value>,
    binding: &Value,
    obs: &[(u32, Value)],
    args: &Value,
) -> (Vec<Value>, Value) {
    let mut rows = Vec::new();
    let mut rejected = raw.len().saturating_sub(MAX_LEVELS);
    let mut ids = BTreeSet::new();
    let mut authored_groups = BTreeSet::new();
    let planning_only = args.is_null();
    for (ordinal, v) in raw.into_iter().take(MAX_LEVELS).enumerate() {
        let Ok(l) = serde_json::from_value::<Level>(v) else {
            rejected += 1;
            continue;
        };
        if !clean(&l.level_id, 64) || !ids.insert(l.level_id.clone()) {
            rejected += 1;
            continue;
        }
        let elev_refs = resolve_refs(&l.elevation_references, binding, obs);
        let elev_refs_valid =
            !elev_refs.is_empty() && elev_refs.len() == l.elevation_references.len();
        let plan = l
            .plan_reference
            .as_ref()
            .and_then(|r| resolve_plan_reference(r, binding, obs));
        let level_key = if planning_only {
            canonical_key("level", &l.level_id, 64)
        } else {
            l.level_id.clone()
        };
        let registration=l.registration.as_ref().and_then(|r|{
            if !clean(&r.anchor_id,64)
                || r.source_anchor_xy.is_some_and(|p|p.iter().any(|v|!v.is_finite()))
                || r.rotation_degrees.is_some_and(|v|!v.is_finite())
                || r.mm_per_source_unit.is_some_and(|v|!v.is_finite()||v<=0.)
                || r.world_anchor_xy_mm.iter().any(|v|!(-1_000_000_000..=1_000_000_000).contains(v))
            {return None;}
            let refs=resolve_refs(&r.references,binding,obs);
            let inside=r.source_anchor_xy.is_some_and(|xy|plan.as_ref().is_some_and(|p|region_contains(&p["region_xy"],xy)));
            let point=inside&&r.source_anchor_xy.is_some_and(|xy|actual_point_match(&refs,obs,xy));
            let refs_valid=!refs.is_empty()&&refs.len()==r.references.len();
            let source_transform_complete=r.source_anchor_xy.is_some()&&r.rotation_degrees.is_some()&&r.mm_per_source_unit.is_some();
            let complete_source=refs_valid&&inside&&source_transform_complete;
            let anchor_key=if planning_only {canonical_key("anchor",&r.anchor_id,64)}else{r.anchor_id.clone()};
            Some(json!({"anchor_id":anchor_key,"declared_anchor_id":r.anchor_id,"source_anchor_xy":r.source_anchor_xy,"world_anchor_xy_mm":r.world_anchor_xy_mm,"rotation_degrees":r.rotation_degrees,"mm_per_source_unit":r.mm_per_source_unit,"declared_basis":r.basis,"effective_basis":effective(r.basis,complete_source,complete_source),"execution_basis":if complete_source&&point&&matches!(r.basis,Basis::SourceReferenced){"source_referenced"}else{"adjustable_assumption"},"nominal_registration_ready":true,"source_transform_complete":source_transform_complete,"references":refs,"reference_coverage":reference_coverage(r.references.len(),refs.len()),"reference_integrity_verified":refs_valid,"anchor_in_plan_region":inside,"native_source_point_matched":point,"direction_advisory":direction_advisory(r,point,plan.as_ref(),binding,obs),"orientation_verified":false,"shared_physical_point_verified":false,"scale_verified":false}))
        });
        let group_key = if planning_only {
            let candidate = l
                .group
                .as_ref()
                .filter(|key| native_key(key, 16) && !authored_groups.contains(*key))
                .cloned();
            let generated = format!(
                "floor-{:03}-{}",
                ordinal + 1,
                &crate::agent_loop::hash(l.level_id.as_bytes())[..5]
            );
            let key = candidate.unwrap_or(generated);
            if !authored_groups.insert(key.clone()) {
                rejected += 1;
                continue;
            }
            Some(key)
        } else {
            l.group.clone()
        };
        let group=group_key.as_ref().map(|key|{
            let instances=args["instances"].as_array().into_iter().flatten().filter(|i|i["group"]==*key).collect::<Vec<_>>();
            let matches=instances.iter().filter(|i|l.elevation_mm.is_some_and(|z|i["origin_mm"][2].as_i64()==Some(z))).count();
            json!({"group":key,"declared_group":l.group,"derived_group_key":l.group.as_ref()!=Some(key),"actual_layout_instance_count":instances.len(),"actual_layout_instance_keys":instances.iter().map(|i|i["key"].clone()).collect::<Vec<_>>(),"origin_elevation_match_count":matches,"group_exists_in_plan":!instances.is_empty(),"all_origins_match_nominal_elevation":!instances.is_empty()&&matches==instances.len(),"native_floor_stage_verified":false})
        });
        let elevation_basis =
            effective(l.elevation_basis, elev_refs_valid, l.elevation_mm.is_some());
        let source_execution = matches!(elevation_basis, Basis::SourceReferenced)
            && registration
                .as_ref()
                .is_some_and(|r| r["execution_basis"] == "source_referenced")
            && plan
                .as_ref()
                .is_some_and(|p| p["kind"] != "reference_set_candidate");
        rows.push(json!({"level_id":level_key,"declared_level_id":l.level_id,"elevation_mm":l.elevation_mm,"elevation_basis":elevation_basis,"execution_basis":if source_execution{"source_referenced"}else{"adjustable_assumption"},"elevation_references":elev_refs,"elevation_reference_coverage":reference_coverage(l.elevation_references.len(),elev_refs.len()),"elevation_reference_integrity_verified":elev_refs_valid,"plan_reference":plan,"registration_declared":l.registration.is_some(),"registration":registration,"group_binding":group,"source_confirmation_required":!source_execution,"stage_state":"planned_not_native_verified","survey_verified":false}));
    }
    let mut anchors = BTreeMap::<String, ([i64; 2], usize, bool)>::new();
    let mut groups = BTreeMap::<String, usize>::new();
    for l in &rows {
        let r = &l["registration"];
        if let (Some(key), Ok(xy)) = (
            r["anchor_id"].as_str(),
            serde_json::from_value::<[i64; 2]>(r["world_anchor_xy_mm"].clone()),
        ) {
            let a = anchors.entry(key.to_owned()).or_insert((xy, 0, true));
            a.1 += 1;
            a.2 &= a.0 == xy;
        }
        if let Some(key) = l["group_binding"]["group"].as_str() {
            *groups.entry(key.to_owned()).or_default() += 1;
        }
    }
    let mut schedule = 0;
    let mut registered = 0;
    let mut floor_groups = 0;
    let mut native_point_matches = 0;
    let total_levels = rows.len();
    let one_common_anchor = anchors.len() == 1;
    for l in &mut rows {
        let plan_visual = l["plan_reference"]["kind"] != "reference_set_candidate";
        let registration = &mut l["registration"];
        if let Some(key) = registration["anchor_id"].as_str() {
            let a = &anchors[key];
            let shared = one_common_anchor && a.1 >= 2 && a.1 == total_levels && a.2;
            registration["common_nominal_world_anchor_consistent"] = json!(shared);
            if shared
                && registration["anchor_in_plan_region"] == true
                && registration["reference_integrity_verified"] == true
                && registration["effective_basis"] == "source_referenced"
                && plan_visual
            {
                registered += 1;
            }
            if registration["native_source_point_matched"] == true {
                native_point_matches += 1;
            }
        }
        if l["elevation_mm"].is_number()
            && l["elevation_reference_integrity_verified"] == true
            && l["elevation_basis"] == "source_referenced"
        {
            schedule += 1;
        }
        let source_level_bound = l["elevation_basis"] == "source_referenced"
            && l["plan_reference"].is_object()
            && l["plan_reference"]["kind"] != "reference_set_candidate";
        let g = &mut l["group_binding"];
        if let Some(key) = g["group"].as_str() {
            let unique = groups[key] == 1;
            g["unique_level_group"] = json!(unique);
            if unique && source_level_bound && g["all_origins_match_nominal_elevation"] == true {
                floor_groups += 1;
            }
        }
    }
    let n = rows.len();
    (
        rows,
        json!({"level_count":n,"rejected_level_count":rejected,"levels_with_referenced_elevation":schedule,"levels_with_bound_plan_and_consistent_nominal_common_anchor":registered,"levels_with_actual_raw_point_match":native_point_matches,"levels_with_unique_layout_group_origin_match":floor_groups,"missing_level_schedule":n==0||schedule!=n,"missing_common_anchor_registration":n<2||registered!=n,"missing_floor_group_binding":n==0||floor_groups!=n,"native_floor_stage_verified":false,"survey_verified":false}),
    )
}

#[cfg(test)]
mod direction_tests {
    use super::*;
    #[test]
    fn one_point_cannot_prove_orientation_and_flipped_direction_conflicts() {
        let binding = json!({"cad_drawing":{"source_sha256":"source"}});
        let observation = json!({"schema":"tomoai.cad-region-evidence/1","source_sha256":"source","kind":"geometry","region_xy":[-10,-10,10,10],"rows":[{"row":{"curve":{"kind":"line","start":[0,0,0],"end":[1,0,0]}}}]});
        let obs = vec![(7, observation)];
        let raw_ref = json!({"kind":"cad_region","receipt_id":7,"row_index":1});
        let reference = reference(
            &serde_json::from_value(raw_ref.clone()).unwrap(),
            &binding,
            &obs,
        )
        .unwrap();
        let plan = json!({"region_xy":[-10,-10,10,10]});
        let raw = json!({"anchor_id":"same","source_anchor_xy":[0,0],"world_anchor_xy_mm":[1000,2000],"rotation_degrees":180,"mm_per_source_unit":1,"basis":"source_referenced","references":[raw_ref]});
        let r: Registration = serde_json::from_value(raw.clone()).unwrap();
        let anchor = actual_point_match(&[reference], &obs, [0., 0.]);
        assert!(anchor);
        assert_eq!(
            direction_advisory(&r, anchor, Some(&plan), &binding, &obs)["state"],
            "unknown"
        );
        let mut with = raw;
        with["direction_landmark"] = json!({"source_point_xy":[1,0],"expected_world_direction_xy":[1,0],"references":[raw_ref]});
        let r: Registration = serde_json::from_value(with.clone()).unwrap();
        let result = direction_advisory(&r, anchor, Some(&plan), &binding, &obs);
        assert_eq!(result["state"], "nominal_direction_conflict");
        assert_eq!(result["nominal_direction_angle_difference_degrees"], 180.0);
        assert_eq!(result["orientation_verified"], false);
        with["rotation_degrees"] = json!(0);
        let r: Registration = serde_json::from_value(with).unwrap();
        let result = direction_advisory(&r, anchor, Some(&plan), &binding, &obs);
        assert_eq!(result["state"], "nominal_direction_aligned");
        assert_eq!(result["shared_physical_direction_verified"], false);
    }
}
