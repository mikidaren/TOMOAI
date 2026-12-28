//! Explicit straight-wall openings using the existing exact region extrusion.
//! A ground-bound door is an outer boundary notch, a window an inner loop.
use crate::component_layout_analytic::{shapes_overlap, AnalyticShape};
use crate::types::{ErrorCode, Fault, Result};
use crate::window_family::{add, native_family_instance, Bounds};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const FAMILY_ID: &str = "straight_wall_openings/1";
type P = [i64; 3];
type Q = [i64; 2];
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Opening {
    key: String,
    kind: String,
    offset_mm: i64,
    bottom_mm: i64,
    width_mm: i64,
    height_mm: i64,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Occurrence {
    key: String,
    group: String,
    origin_mm: P,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Wall {
    family_id: String,
    key: String,
    span_axis: String,
    length_mm: i64,
    thickness_mm: i64,
    height_mm: i64,
    material: String,
    openings: Vec<Opening>,
    occurrences: Vec<Occurrence>,
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn axis(span: &str) -> Result<usize> {
    match span {
        "positive_x" => Ok(1),
        "positive_y" => Ok(0),
        _ => Err(bad("wall span axis must be positive_x or positive_y")),
    }
}
fn profile_point(axis: usize, s: i64, z: i64) -> Q {
    if axis == 1 {
        [z, s]
    } else {
        [s, z]
    }
}
fn box_for(axis: usize, o: &Opening, t: i64) -> (P, P) {
    if axis == 1 {
        ([o.offset_mm, 0, o.bottom_mm], [o.width_mm, t, o.height_mm])
    } else {
        ([0, o.offset_mm, o.bottom_mm], [t, o.width_mm, o.height_mm])
    }
}
fn rect(o: &Opening) -> [i64; 4] {
    [
        o.offset_mm,
        o.bottom_mm,
        o.offset_mm + o.width_mm,
        o.bottom_mm + o.height_mm,
    ]
}
fn profile(w: &Wall) -> Result<Value> {
    let axis = axis(&w.span_axis)?;
    if w.family_id != FAMILY_ID
        || ![w.length_mm, w.thickness_mm, w.height_mm]
            .iter()
            .all(|n| (1..=1_000_000_000).contains(n))
        || w.occurrences.is_empty()
    {
        return Err(bad(
            "wall requires positive dimensions and native placements",
        ));
    }
    let mut keys = BTreeSet::new();
    for o in &w.openings {
        if !keys.insert(&o.key)
            || !["door", "window"].contains(&o.kind.as_str())
            || o.offset_mm <= 0
            || o.bottom_mm < 0
            || o.width_mm <= 0
            || o.height_mm <= 0
            || o.offset_mm
                .checked_add(o.width_mm)
                .is_none_or(|n| n >= w.length_mm)
            || o.bottom_mm
                .checked_add(o.height_mm)
                .is_none_or(|n| n >= w.height_mm)
            || (o.bottom_mm == 0) != (o.kind == "door")
        {
            return Err(bad("rough opening must leave both side piers and wall head; ground-bound door requires bottom=0, window needs positive sill"));
        }
    }
    for (i, a) in w.openings.iter().enumerate() {
        for b in &w.openings[i + 1..] {
            let a = rect(a);
            let b = rect(b);
            if a[0].max(b[0]) <= a[2].min(b[2]) && a[1].max(b[1]) <= a[3].min(b[3]) {
                return Err(bad("rough openings touch or overlap; declare one aperture or separate material piers"));
            }
        }
    }
    let mut doors = w
        .openings
        .iter()
        .filter(|o| o.kind == "door")
        .collect::<Vec<_>>();
    doors.sort_by_key(|o| o.offset_mm);
    let mut outer = vec![profile_point(axis, 0, 0)];
    for o in doors {
        for [s, z] in [
            [o.offset_mm, 0],
            [o.offset_mm, o.height_mm],
            [o.offset_mm + o.width_mm, o.height_mm],
            [o.offset_mm + o.width_mm, 0],
        ] {
            outer.push(profile_point(axis, s, z));
        }
    }
    for [s, z] in [
        [w.length_mm, 0],
        [w.length_mm, w.height_mm],
        [0, w.height_mm],
    ] {
        outer.push(profile_point(axis, s, z));
    }
    let holes = w
        .openings
        .iter()
        .filter(|o| o.kind == "window")
        .map(|o| {
            let [l, b, r, t] = rect(o);
            [[l, b], [r, b], [r, t], [l, t]].map(|[s, z]| profile_point(axis, s, z))
        })
        .collect::<Vec<_>>();
    // Region deserialization independently normalizes all exact ring
    // orientations and rejects invalid topology; no material filling.
    Ok(
        json!({"kind":"planar_plate_prism","axis":axis,"origin_mm":[0,0,0],"profile":{"outer_mm":outer,"holes_mm":holes},"depth_mm":w.thickness_mm}),
    )
}
pub(crate) fn schema() -> Value {
    let obj = |p: Value| {
        let req = p.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        json!({"type":"object","additionalProperties":false,"required":req,"properties":p})
    };
    let key = json!({"type":"string","pattern":"^[a-zA-Z0-9_-]{1,64}$"});
    let dim = json!({"type":"integer","minimum":1,"maximum":1000000000});
    json!({"type":"array","minItems":1,"description":"A single continuous straight wall with explicit rough apertures. Door notches reach base, windows are true inner loops. No inferred unseen openings or wall framing.","items":obj(json!({"family_id":{"const":FAMILY_ID},"key":key,"span_axis":{"enum":["positive_x","positive_y"]},"length_mm":dim,"thickness_mm":dim,"height_mm":dim,"material":key,
        "openings":{"type":"array","items":obj(json!({"key":key,"kind":{"enum":["door","window"]},"offset_mm":dim,"bottom_mm":{"type":"integer","minimum":0,"maximum":1000000000},"width_mm":dim,"height_mm":dim}))},
        "occurrences":{"type":"array","minItems":1,"items":obj(json!({"key":key,"group":key,"origin_mm":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"integer","minimum":-1000000000,"maximum":1000000000}}}))}
    }))})
}
pub(crate) fn catalog_entry() -> Value {
    json!({"family_id":FAMILY_ID,"version":1,"source":"self_authored_builtin","display_name":"Straight wall with explicit door/window rough apertures","parameter_schema":schema()["items"],"native_compiler":"tomoai_prepare_analytic_component_layout / wall_opening_families","native_representation":"one exact closed native region prism; door outer notches and window inner rings","regenerate_from_parameter_recipe":true,"source_openings_inferred":false,"structural_verified":false})
}
pub(crate) fn expand(v: &mut Value) -> Result<Option<Value>> {
    let Some(raw) = v
        .as_object_mut()
        .and_then(|o| o.remove("wall_opening_families"))
    else {
        return Ok(None);
    };
    if v["evidence"] != json!({"kind":"explicit_concept"}) {
        return Err(bad(
            "wall opening family requires explicit concept source dimensions",
        ));
    }
    let rows: Vec<Wall> = serde_json::from_value(raw)
        .map_err(|_| bad("wall_opening_families: use the declared rough aperture recipe"))?;
    if rows.is_empty() {
        return Err(bad("provide at least one wall family"));
    }
    let mut protos = Vec::new();
    let mut instances = Vec::new();
    let mut receipts = Vec::new();
    for w in rows {
        let ax = axis(&w.span_axis)?;
        let shape = profile(&w)?;
        let extent = if ax == 1 {
            [w.length_mm, w.thickness_mm, w.height_mm]
        } else {
            [w.thickness_mm, w.length_mm, w.height_mm]
        };
        protos.push(json!({"key":w.key,"extent_mm":extent,"parts":[{"key":"wall","role":"wall","material":w.material,"shape":shape,"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Explicit straight wall with declared rough apertures; no hidden opening inference."}],"protected_voids":[]}));
        let mut bindings = Vec::new();
        for o in &w.occurrences {
            instances.push(
                json!({"key":o.key,"prototype":w.key,"group":o.group,"origin_mm":o.origin_mm}),
            );
            let holes=w.openings.iter().map(|h|{let (p,s)=box_for(ax,h,w.thickness_mm);Ok(json!({"opening_key":h.key,"kind":h.kind,"rough_opening_mm":{"origin_mm":add(o.origin_mm,p)?,"size_mm":s},"boundary_type":if h.kind=="door"{"outer_notch"}else{"inner_loop"}}))}).collect::<Result<Vec<_>>>()?;
            bindings.push(json!({"occurrence_key":o.key,"group":o.group,"rough_openings":holes,"instance_origin_mm":o.origin_mm}));
        }
        receipts.push(json!({"family_id":FAMILY_ID,"prototype":w.key,"parameter_recipe":w,"bindings":bindings,"native_wall_member_count":1,"opening_fill_inferred":false}));
    }
    v["prototypes"]
        .as_array_mut()
        .ok_or_else(|| bad("prototypes array required"))?
        .extend(protos);
    v["instances"]
        .as_array_mut()
        .ok_or_else(|| bad("instances array required"))?
        .extend(instances);
    Ok(Some(
        json!({"schema":"tomoai.straight-wall-opening-family-plan/1","families":receipts,"actual_geometry_generated":false,"source_openings_inferred":false}),
    ))
}
/// Native profile caps were already proven against their exact source rings.
fn actual_cap_binding(
    body: &Value,
    axis: usize,
    depth: i64,
    o: &Opening,
    side: i64,
) -> Result<Value> {
    let table = |k: &str| -> Result<BTreeMap<&str, &Value>> {
        body[k]
            .as_array()
            .ok_or_else(|| bad("native wall topology table"))?
            .iter()
            .map(|v| {
                Ok((
                    v["id"].as_str().ok_or_else(|| bad("native topology ID"))?,
                    v,
                ))
            })
            .collect()
    };
    let (vs, es, cs, ls) = (
        table("vertices")?,
        table("edges")?,
        table("coedges")?,
        table("loops")?,
    );
    let coords = |id: &str| -> Result<[f64; 3]> {
        let p = &vs.get(id).ok_or_else(|| bad("native wall vertex"))?["position"];
        Ok([
            p["x"].as_f64().ok_or_else(|| bad("x"))?,
            p["y"].as_f64().ok_or_else(|| bad("y"))?,
            p["z"].as_f64().ok_or_else(|| bad("z"))?,
        ])
    };
    let ring = |id: &str| -> Result<Vec<&str>> {
        ls.get(id).ok_or_else(|| bad("native wall loop"))?["coedges"]
            .as_array()
            .ok_or_else(|| bad("native wall coedges"))?
            .iter()
            .map(|r| {
                let c = cs
                    .get(r.as_str().ok_or_else(|| bad("coedge ID"))?)
                    .ok_or_else(|| bad("coedge"))?;
                let e = es
                    .get(c["edge"].as_str().ok_or_else(|| bad("edge ID"))?)
                    .ok_or_else(|| bad("edge"))?;
                e[if c["orientation"] == "forward" {
                    "start"
                } else {
                    "end"
                }]
                .as_str()
                .ok_or_else(|| bad("endpoint ID"))
            })
            .collect()
    };
    let [u, v, _] = crate::profile_prism::axes(axis)?;
    let [l, b, r, t] = rect(o);
    let corners = [[l, b], [r, b], [r, t], [l, t]].map(|[s, z]| profile_point(axis, s, z));
    for f in body["faces"]
        .as_array()
        .ok_or_else(|| bad("native wall faces"))?
    {
        let outer = f["outer_loop"]
            .as_str()
            .ok_or_else(|| bad("native cap loop"))?;
        let rr = ring(outer)?;
        if !rr
            .iter()
            .all(|id| coords(id).is_ok_and(|p| (p[axis] - side as f64 / 1000.).abs() <= 1e-8))
        {
            continue;
        }
        let mut candidates = Vec::new();
        if o.kind == "door" {
            candidates.push(outer)
        } else {
            for h in f["inner_loops"]
                .as_array()
                .ok_or_else(|| bad("native cap holes"))?
            {
                candidates.push(h.as_str().ok_or_else(|| bad("native hole ID"))?)
            }
        }
        for candidate in candidates {
            let rr = ring(candidate)?;
            if o.kind == "window" && rr.len() != 4 {
                continue;
            }
            let mut ids = Vec::new();
            for c in corners {
                let mut m = rr.iter().filter(|id| {
                    coords(id).is_ok_and(|p| {
                        (p[u] - c[0] as f64 / 1000.).abs() <= 1e-8
                            && (p[v] - c[1] as f64 / 1000.).abs() <= 1e-8
                    })
                });
                if let Some(id) = m.next() {
                    if m.next().is_none() {
                        ids.push(*id)
                    }
                }
            }
            if ids.len() == 4 {
                return Ok(
                    json!({"face_id":f["id"],"boundary_loop_id":candidate,"actual_corner_vertex_ids":ids,"depth_local_mm":side}),
                );
            }
        }
    }
    let _ = depth;
    Err(bad(
        "native wall cap does not carry the declared rough opening boundary",
    ))
}
pub(crate) fn verify_native(plan: &Value, cp: &Value) -> Result<Value> {
    let graph = cp["edits"]
        .as_array()
        .and_then(|a| {
            a.iter()
                .rev()
                .filter_map(|e| e.get("document"))
                .find(|g| g["schema"] == "tomo.document-graph/1")
        })
        .ok_or_else(|| bad("wall native graph"))?;
    let mut actual = BTreeMap::<(String, String), Bounds>::new();
    for r in plan["world_components"]
        .as_array()
        .ok_or_else(|| bad("wall world list"))?
    {
        let lo: P =
            serde_json::from_value(r["bounds_mm"]["min_mm"].clone()).map_err(|_| bad("minimum"))?;
        let hi: P =
            serde_json::from_value(r["bounds_mm"]["max_mm"].clone()).map_err(|_| bad("maximum"))?;
        actual.insert(
            (
                r["instance"]
                    .as_str()
                    .ok_or_else(|| bad("instance"))?
                    .into(),
                r["definition_body"]
                    .as_str()
                    .ok_or_else(|| bad("body"))?
                    .into(),
            ),
            (lo.map(|n| n as f64 / 1000.), hi.map(|n| n as f64 / 1000.)),
        );
    }
    let mut relations = Vec::new();
    for f in plan["straight_wall_opening_families"]["families"]
        .as_array()
        .ok_or_else(|| bad("wall family plan"))?
    {
        let w: Wall = serde_json::from_value(f["parameter_recipe"].clone())
            .map_err(|_| bad("wall recipe"))?;
        let ax = axis(&w.span_axis)?;
        for r in f["bindings"]
            .as_array()
            .ok_or_else(|| bad("wall bindings"))?
        {
            let i = r["occurrence_key"]
                .as_str()
                .ok_or_else(|| bad("wall occurrence"))?;
            let native = native_family_instance(graph, i, &w.key, &actual)?;
            let members = native["members"]
                .as_array()
                .ok_or_else(|| bad("wall members"))?;
            if members.len() != 1 {
                return Err(bad("wall family is not one native closed body"));
            }
            let object = graph["objects"]
                .as_array()
                .ok_or_else(|| bad("wall native objects"))?
                .iter()
                .find(|o| o["id"] == members[0]["object_uuid"])
                .ok_or_else(|| bad("wall native object"))?;
            let body: Value = serde_json::from_str(
                object["geometry"]["entity"]["archive"]
                    .as_str()
                    .ok_or_else(|| bad("wall native archive"))?,
            )
            .map_err(|_| bad("wall native body"))?;
            let world = plan["world_components"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["instance"] == i && v["definition_body"] == members[0]["body_id"])
                .ok_or_else(|| bad("wall native world shape"))?;
            let shape: AnalyticShape = serde_json::from_value(world["shape"].clone())
                .map_err(|_| bad("wall actual verified shape"))?;
            let origin: P = serde_json::from_value(r["instance_origin_mm"].clone())
                .map_err(|_| bad("wall instance origin"))?;
            let mut openings = Vec::new();
            for o in &w.openings {
                let (p, s) = box_for(ax, o, w.thickness_mm);
                let world_origin = add(origin, p)?;
                if shapes_overlap(
                    shape,
                    AnalyticShape::RectPrism {
                        origin_mm: world_origin,
                        size_mm: s,
                    },
                )? {
                    return Err(bad("native wall material intrudes declared rough opening"));
                }
                openings.push(json!({"opening_key":o.key,"kind":o.kind,"rough_opening_mm":{"origin_mm":world_origin,"size_mm":s},"boundary_type":if o.kind=="door"{"outer_notch"}else{"inner_loop"},"entry":actual_cap_binding(&body,ax,w.thickness_mm,o,0)?,"exit":actual_cap_binding(&body,ax,w.thickness_mm,o,w.thickness_mm)?,"native_wall_material_intrusion":false}));
            }
            relations.push(json!({"family_id":FAMILY_ID,"occurrence_key":i,"logical_wall":native,"rough_openings":openings,"source_openings_inferred":false}));
        }
    }
    Ok(
        json!({"schema":"tomoai.straight-wall-opening-native-proof/1","state":"cold_single_wall_with_rough_openings_verified","logical_wall_count":relations.len(),"native_relations":relations,"structural_verified":false,"project_write_authorized":false}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn straight() -> Value {
        json!({"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":"wall-test","evidence":{"kind":"explicit_concept"},
            "materials":[{"key":"masonry","rgb":[185,183,173]}],"prototypes":[],"instances":[],
            "wall_opening_families":[{"family_id":FAMILY_ID,"key":"wall","span_axis":"positive_x","length_mm":6000,"thickness_mm":240,"height_mm":3000,"material":"masonry",
              "openings":[{"key":"entry","kind":"door","offset_mm":800,"bottom_mm":0,"width_mm":900,"height_mm":2100},{"key":"light","kind":"window","offset_mm":3200,"bottom_mm":900,"width_mm":1300,"height_mm":1200}],
              "occurrences":[{"key":"wall-a","group":"floor-one","origin_mm":[1250,375,2800]}]}]})
    }
    fn irregular() -> Value {
        json!({"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":"wall-test","evidence":{"kind":"explicit_concept"},"materials":[{"key":"masonry","rgb":[185,183,173]}],
          "prototypes":[{"key":"wall","extent_mm":[6000,4000,3000],"parts":[{"key":"wall","role":"wall","material":"masonry","repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Generic explicit L wall footprint, no inferred apertures.","shape":{"kind":"planar_plate_prism","origin_mm":[0,0,0],"profile":{"outer_mm":[[0,0],[6000,0],[6000,240],[240,240],[240,4000],[0,4000]],"holes_mm":[]},"depth_mm":3000}}],"protected_voids":[]}],
          "instances":[{"key":"wall-a","prototype":"wall","group":"floor-one","origin_mm":[-2300,8150,6200]}]})
    }
    #[test]
    fn straight_wall_two_apertures_leave_one_bound_native_profile() {
        for span in ["positive_x", "positive_y"] {
            let mut r = straight();
            r["wall_opening_families"][0]["span_axis"] = json!(span);
            let p = crate::component_layout_analytic::prepare_analytic_component_layout(
                &serde_json::to_vec(&r).unwrap(),
            )
            .unwrap();
            assert_eq!(p["native_bodies"].as_array().unwrap().len(), 1);
            assert_eq!(p["world_components"].as_array().unwrap().len(), 1);
            let w = &p["straight_wall_opening_families"]["families"][0];
            let shape: AnalyticShape =
                serde_json::from_value(p["world_components"][0]["shape"].clone()).unwrap();
            for ap in w["bindings"][0]["rough_openings"].as_array().unwrap() {
                let o =
                    serde_json::from_value(ap["rough_opening_mm"]["origin_mm"].clone()).unwrap();
                let s = serde_json::from_value(ap["rough_opening_mm"]["size_mm"].clone()).unwrap();
                assert!(!shapes_overlap(
                    shape,
                    AnalyticShape::RectPrism {
                        origin_mm: o,
                        size_mm: s
                    }
                )
                .unwrap());
            }
            assert_eq!(
                p["native_bodies"][0]["shape"]["profile"]["holes_mm"]
                    .as_array()
                    .unwrap()
                    .len(),
                1
            );
        }
    }
    #[test]
    #[ignore = "requires actual pinned local native CLI"]
    fn actual_mcp_native_straight_wall_and_irregular_stock() {
        let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_NATIVE_CLI").unwrap());
        let pin = std::env::var("TOMOAI_NATIVE_SHA256").unwrap();
        let out =
            std::path::PathBuf::from(std::env::var_os("TOMOAI_WALL_OPENINGS_NATIVE_OUT").unwrap());
        std::fs::create_dir(&out).unwrap();
        let mut side = irregular();
        side["prototypes"][0]["parts"][0]["shape"]["side_opening"] =
            json!({"through_axis":1,"origin_mm":[2000,0,900],"size_mm":[1300,240,1200]});
        for (i, r) in [straight(), irregular(), side].into_iter().enumerate() {
            let mut mcp = crate::mcp::LocalAgentMcp::default();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            mcp.exchange(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"native-wall-opening-proof","version":"1"}}})).unwrap(),deadline).unwrap();
            mcp.exchange(
                br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
                deadline,
            )
            .unwrap();
            let msg = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_prepare_analytic_component_layout","arguments":r}});
            let reply = mcp
                .exchange(&serde_json::to_vec(&msg).unwrap(), deadline)
                .unwrap()
                .unwrap();
            let env: Value = serde_json::from_slice(&reply).unwrap();
            assert_ne!(env["result"]["isError"], true, "{env}");
            let p = env["result"]["structuredContent"].clone();
            let result=crate::reference_runner::run_agent_draft(&p,&json!({"tool":"analytic_component_layout","source_evidence":{"state":"explicit_concept"}}),&native,&pin,&out.join(format!("wall-{i}"))).unwrap();
            assert_eq!(result["state"], "isolated_native_document_verified");
            assert_eq!(result["actual_occurrence_bounds_checked"], 1);
            if i == 0 {
                let proof = &result["straight_wall_opening_family_proof"];
                assert_eq!(proof["logical_wall_count"], 1);
                let ap = proof["native_relations"][0]["rough_openings"]
                    .as_array()
                    .unwrap();
                assert_eq!(ap.len(), 2);
                assert_eq!(ap[0]["boundary_type"], "outer_notch");
                assert_eq!(ap[1]["boundary_type"], "inner_loop");
                assert_eq!(
                    result["geometry"]["actual_solids"][0]["inner_rings_per_cap"],
                    1
                );
            } else if i == 1 {
                assert!(result.get("straight_wall_opening_family_proof").is_none());
                assert_eq!(
                    result["geometry"]["actual_solids"][0]["inner_rings_per_cap"],
                    0
                );
            } else {
                let proof = &result["geometry"]["actual_solids"][0];
                assert_eq!(proof["faces"], 12);
                assert_eq!(
                    proof["side_opening"]["actual_outer_wall_rims"]
                        .as_array()
                        .unwrap()
                        .len(),
                    2
                );
                assert_eq!(proof["volume_m3"]["numerator"], "13305600000");
                let rel = &result["analytic_occurrence_proof"]["actual_world_components"][0]
                    ["native_wall_opening_relation"];
                assert_eq!(
                    rel["world_rough_opening_mm"]["origin_mm"],
                    json!([-300, 8150, 7100])
                );
                assert!(rel["native_object_uuid"].is_string());
            }
        }
    }
}
