//! Deterministic closed single-leaf door and its threshold-free host opening.
//! Native geometry uses the standard component layout, not a new CAD engine.
use crate::types::{ErrorCode, Fault, Result};
use crate::window_family::{add, bounds, inside, native_family_instance, overlap, volume, Bounds};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const FAMILY_ID: &str = "single_leaf_rectangular_door/1";
type V3 = [i64; 3];
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Occurrence {
    key: String,
    group: String,
    origin_mm: V3,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Door {
    family_id: String,
    #[serde(default = "default_axis")]
    wall_axis: String,
    key: String,
    wall_size_mm: V3,
    opening_x_mm: i64,
    clear_width_mm: i64,
    clear_height_mm: i64,
    frame_width_mm: i64,
    frame_depth_mm: i64,
    frame_offset_mm: i64,
    leaf_depth_mm: i64,
    leaf_clearance_mm: i64,
    hinge_side: String,
    swing_toward: String,
    wall_material: String,
    frame_material: String,
    leaf_material: String,
    occurrences: Vec<Occurrence>,
}
fn default_axis() -> String {
    "positive_x".into()
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn rect(o: V3, s: V3) -> Value {
    json!({"origin_mm":o,"size_mm":s})
}
fn leaf(key: &str, role: &str, mat: &str, o: V3, s: V3) -> Value {
    json!({"key":key,"role":role,"material":mat,"rect":rect(o,s),"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Self-authored adjustable single-leaf door family; nominal dimensions."})
}
fn proto(key: &str, extent: V3, parts: Vec<Value>, voids: Vec<Value>) -> Value {
    json!({"key":key,"extent_mm":extent,"local_min_mm":[0,0,0],"parts":parts,"protected_voids":voids})
}
fn placed(key: &str, prototype: &str, group: &str, origin: V3) -> Value {
    json!({"key":key,"prototype":prototype,"group":group,"origin_mm":origin})
}

// Rotate local boxes by +90 degrees around Z, translated into the lower-corner chart.
fn turn_rect(o: V3, s: V3, depth: i64, turn: bool) -> (V3, V3) {
    if turn {
        ([depth - o[1] - s[1], o[0], o[2]], [s[1], s[0], s[2]])
    } else {
        (o, s)
    }
}
fn oriented_rect(origin: V3, o: V3, s: V3, depth: i64, turn: bool) -> Result<Value> {
    let (o, s) = turn_rect(o, s, depth, turn);
    Ok(rect(add(origin, o)?, s))
}
fn turn_proto(p: &mut Value, depth: i64) -> Result<()> {
    let size: V3 =
        serde_json::from_value(p["extent_mm"].clone()).map_err(|_| bad("door prototype extent"))?;
    p["extent_mm"] = json!([size[1], size[0], size[2]]);
    let rotate = |r: &mut Value| -> Result<()> {
        let o: V3 =
            serde_json::from_value(r["origin_mm"].clone()).map_err(|_| bad("door part origin"))?;
        let s: V3 =
            serde_json::from_value(r["size_mm"].clone()).map_err(|_| bad("door part size"))?;
        let (o, s) = turn_rect(o, s, depth, true);
        *r = rect(o, s);
        Ok(())
    };
    for part in p["parts"].as_array_mut().unwrap() {
        rotate(&mut part["rect"])?;
    }
    for r in p["protected_voids"].as_array_mut().unwrap() {
        rotate(r)?;
    }
    Ok(())
}
pub(crate) fn schema() -> Value {
    let obj = |p: Value| {
        let req = p.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        json!({"type":"object","additionalProperties":false,"required":req,"properties":p})
    };
    let key = json!({"type":"string","pattern":"^[a-zA-Z0-9_-]{1,64}$"});
    let dim = json!({"type":"integer","minimum":1,"maximum":100000});
    let zero = json!({"type":"integer","minimum":0,"maximum":100000});
    let mut schema = json!({"type":"array","minItems":1,"items":obj(json!({
        "family_id":{"const":FAMILY_ID},"key":key,"wall_size_mm":{"type":"array","minItems":3,"maxItems":3,"items":dim,"description":"Host X length, Y thickness, Z height."},
        "opening_x_mm":dim,"clear_width_mm":dim,"clear_height_mm":dim,"frame_width_mm":dim,"frame_depth_mm":dim,
        "frame_offset_mm":zero,"leaf_depth_mm":dim,"leaf_clearance_mm":zero,
        "hinge_side":{"enum":["left","right"],"description":"Viewed from local negative Y."},
        "swing_toward":{"enum":["positive_y","negative_y"],"description":"Design swing direction, leaf represented closed, not a swing clearance certificate."},
        "wall_material":key,"frame_material":key,"leaf_material":key,
        "occurrences":{"type":"array","minItems":1,"items":obj(json!({"key":key,"group":key,"origin_mm":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"integer","minimum":-1000000000,"maximum":1000000000}}}))}
    })),"description":"Single closed leaf, no threshold or sill; frame net aperture dimensions, rough width=clear+2 jambs, rough height=clear+top frame; frame offset along local +Y."});
    schema["items"]["properties"]["wall_axis"] = json!({"enum":["positive_x","positive_y"],"description":"Wall span along world X or +90 degree rotation along Y. Instance origin is the lower corner of oriented wall bounds. Default positive_x."});
    schema
}
pub(crate) fn catalog_entry() -> Value {
    json!({"family_id":FAMILY_ID,"version":1,"display_name":"Single-leaf rectangular door in threshold-free host opening","source":"self_authored_builtin","parameter_schema":schema()["items"],"native_compiler":"tomoai_prepare_component_layout / hosted_door_families","native_representation":"3 wall members and 4 door members; separate reusable native Block definitions","open_leaf_geometry_supported":false,"regenerate_from_parameter_recipe":true,"native_blueprint_binding_persisted":false})
}
pub(crate) fn expand(v: &mut Value, analytic: bool) -> Result<Option<Value>> {
    let Some(raw) = v
        .as_object_mut()
        .and_then(|o| o.remove("hosted_door_families"))
    else {
        return Ok(None);
    };
    if v["evidence"] != json!({"kind":"explicit_concept"}) || v.get("module_repeat").is_some() {
        return Err(bad(
            "door families require explicit concept and flat authored instances",
        ));
    }
    let families: Vec<Door> = serde_json::from_value(raw)
        .map_err(|_| bad("hosted_door_families: use the declared single-leaf door schema"))?;
    if families.is_empty() {
        return Err(bad("provide at least one door family"));
    }
    let mut protos = Vec::new();
    let mut instances = Vec::new();
    let mut receipts = Vec::new();
    for f in families {
        let [l, d, h] = f.wall_size_mm;
        let (x, cw, ch, t, fd, y, ld, g) = (
            f.opening_x_mm,
            f.clear_width_mm,
            f.clear_height_mm,
            f.frame_width_mm,
            f.frame_depth_mm,
            f.frame_offset_mm,
            f.leaf_depth_mm,
            f.leaf_clearance_mm,
        );
        if f.family_id != FAMILY_ID
            || ![l, d, h, x, cw, ch, t, fd, ld]
                .iter()
                .all(|n| (1..=100000).contains(n))
            || ![y, g].iter().all(|n| (0..=100000).contains(n))
        {
            return Err(bad(
                "door dimensions must be positive integer mm (offset and clearance may be zero)",
            ));
        }
        let w = cw + 2 * t;
        let z = ch + t;
        if x + w >= l || z >= h || y + fd > d || ld > fd || 2 * g >= cw || 2 * g >= ch {
            return Err(bad("door opening must have side piers and head; frame inside wall depth; leaf inside frame net opening"));
        }
        if !["left", "right"].contains(&f.hinge_side.as_str())
            || !["positive_y", "negative_y"].contains(&f.swing_toward.as_str())
            || f.occurrences.is_empty()
        {
            return Err(bad(
                "door hinge/swing must use declared local directions and placements",
            ));
        }
        let turn = match f.wall_axis.as_str() {
            "positive_x" => false,
            "positive_y" => true,
            _ => return Err(bad("door wall_axis must be positive_x or positive_y")),
        };
        let host = format!("{}-host", f.key);
        let door = format!("{}-door", f.key);
        let ly = if f.swing_toward == "positive_y" {
            fd - ld
        } else {
            0
        };
        let hostparts = vec![
            leaf("left", "wall", &f.wall_material, [0, 0, 0], [x, d, h]),
            leaf(
                "right",
                "wall",
                &f.wall_material,
                [x + w, 0, 0],
                [l - x - w, d, h],
            ),
            leaf("head", "wall", &f.wall_material, [x, 0, z], [w, d, h - z]),
        ];
        let doorparts = vec![
            leaf(
                "jamb-l",
                "facade_frame",
                &f.frame_material,
                [0, 0, 0],
                [t, fd, z],
            ),
            leaf(
                "jamb-r",
                "facade_frame",
                &f.frame_material,
                [t + cw, 0, 0],
                [t, fd, z],
            ),
            leaf(
                "head",
                "facade_frame",
                &f.frame_material,
                [t, 0, ch],
                [cw, fd, t],
            ),
            leaf(
                "leaf",
                "other",
                &f.leaf_material,
                [t + g, ly, g],
                [cw - 2 * g, ld, ch - 2 * g],
            ),
        ];
        let mut air = Vec::new();
        if y > 0 {
            air.push(rect([x, 0, 0], [w, y, z]));
        }
        if y + fd < d {
            air.push(rect([x, y + fd, 0], [w, d - y - fd, z]));
        }
        let mut host_proto = proto(&host, [l, d, h], hostparts, air);
        let mut door_proto = proto(&door, [w, fd, z], doorparts, vec![]);
        if turn {
            turn_proto(&mut host_proto, d)?;
            turn_proto(&mut door_proto, fd)?;
        }
        protos.extend([host_proto, door_proto]);
        let mut relations = Vec::new();
        for o in &f.occurrences {
            let hi = format!("{}-host", o.key);
            let di = format!("{}-door", o.key);
            instances.push(placed(&hi, &host, &o.group, o.origin_mm));
            instances.push(placed(
                &di,
                &door,
                &o.group,
                add(o.origin_mm, turn_rect([x, y, 0], [w, fd, z], d, turn).0)?,
            ));
            relations.push(
                json!({"occurrence_key":o.key,"host_instance":hi,"door_instance":di,"group":o.group,
                "wall_bounds_mm":oriented_rect(o.origin_mm,[0,0,0],[l,d,h],d,turn)?,
                "rough_opening_mm":oriented_rect(o.origin_mm,[x,0,0],[w,d,z],d,turn)?,
                "frame_net_aperture_mm":oriented_rect(o.origin_mm,[x+t,y,0],[cw,fd,ch],d,turn)?,
                "leaf_bounds_mm":oriented_rect(o.origin_mm,[x+t+g,y+ly,g],[cw-2*g,ld,ch-2*g],d,turn)?}),
            );
        }
        receipts.push(json!({"family_id":FAMILY_ID,"host_prototype":host,"door_prototype":door,"parameter_recipe":f,"bindings":relations,"host_representation":"three_disjoint_native_wall_members","threshold_present":false,"leaf_state":"closed","swing_clearance_verified":false}));
    }
    if analytic {
        for p in &mut protos {
            for part in p["parts"].as_array_mut().unwrap() {
                let mut r = part.as_object_mut().unwrap().remove("rect").unwrap();
                r["kind"] = json!("rect_prism");
                part["shape"] = r;
            }
            for r in p["protected_voids"].as_array_mut().unwrap() {
                r["kind"] = json!("rect_prism");
            }
        }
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
        json!({"schema":"tomoai.single-leaf-door-family-plan/1","families":receipts,"actual_geometry_generated":false,"project_write_authorized":false}),
    ))
}
/// Cold native placement/material-complement proof, tied to actual native instance
/// and object IDs (not a model-authored label or a visual inference).
pub(crate) fn verify_native(
    plan: &Value,
    actual: &BTreeMap<(String, String), Bounds>,
    cp: &Value,
) -> Result<Value> {
    let graph = cp["edits"]
        .as_array()
        .and_then(|a| {
            a.iter()
                .rev()
                .filter_map(|e| e.get("document"))
                .find(|g| g["schema"] == "tomo.document-graph/1")
        })
        .ok_or_else(|| bad("native door graph missing"))?;
    let mut relations = Vec::new();
    for f in plan["single_leaf_door_families"]["families"]
        .as_array()
        .ok_or_else(|| bad("door plan missing"))?
    {
        for r in f["bindings"]
            .as_array()
            .ok_or_else(|| bad("door binding missing"))?
        {
            let host = r["host_instance"].as_str().unwrap();
            let door = r["door_instance"].as_str().unwrap();
            let wall = bounds(&r["wall_bounds_mm"])?;
            let rough = bounds(&r["rough_opening_mm"])?;
            let net = bounds(&r["frame_net_aperture_mm"])?;
            let leaf = bounds(&r["leaf_bounds_mm"])?;
            let hs = actual
                .iter()
                .filter(|((i, _), _)| i == host)
                .map(|(_, b)| *b)
                .collect::<Vec<_>>();
            let ds = actual
                .iter()
                .filter(|((i, _), _)| i == door)
                .map(|(_, b)| *b)
                .collect::<Vec<_>>();
            if hs.len() != 3
                || ds.len() != 4
                || !inside(rough, wall)
                || rough.0[2] != wall.0[2]
                || !inside(net, rough)
                || !inside(leaf, net)
                || hs.iter().any(|b| !inside(*b, wall) || overlap(*b, rough))
                || ds.iter().any(|b| !inside(*b, rough))
                || !ds.iter().any(|b| inside(*b, leaf) && inside(leaf, *b))
                || ds.iter().filter(|b| overlap(**b, net)).count() != 1
            {
                return Err(bad(
                    "native door opening, frame or leaf differs from planned family",
                ));
            }
            let want = volume(wall) - volume(rough);
            if (hs.iter().map(|b| volume(*b)).sum::<f64>() - want).abs() > 1e-9 * (1. + want.abs())
            {
                return Err(bad(
                    "native host does not fill wall minus threshold-free opening",
                ));
            }
            let host_id =
                native_family_instance(graph, host, f["host_prototype"].as_str().unwrap(), actual)?;
            let door_id =
                native_family_instance(graph, door, f["door_prototype"].as_str().unwrap(), actual)?;
            relations.push(json!({"family_id":FAMILY_ID,"occurrence_key":r["occurrence_key"],"host":host_id,"door":door_id,"rough_opening_mm":r["rough_opening_mm"],"frame_net_aperture_mm":r["frame_net_aperture_mm"],"leaf_bounds_mm":r["leaf_bounds_mm"],"wall_axis":f["parameter_recipe"]["wall_axis"],"hinge_side":f["parameter_recipe"]["hinge_side"],"swing_toward":f["parameter_recipe"]["swing_toward"]}));
        }
    }
    Ok(
        json!({"schema":"tomoai.single-leaf-door-family-native-proof/1","state":"cold_hosted_door_assembly_verified","verified_host_door_pairs":relations.len(),"native_relations":relations,"host_representation":"three_disjoint_native_wall_members","threshold_present":false,"leaf_state":"closed","native_bounds_tolerance_m":1e-9,"swing_clearance_verified":false,"structural_verified":false,"project_write_authorized":false}),
    )
}
/// Called only after verify_analytic_occurrences has certified every actual
/// native placed shape and independently matched the native graph to the plan.
pub(crate) fn verify_analytic_native(plan: &Value, cp: &Value) -> Result<Value> {
    let mut actual = BTreeMap::new();
    for row in plan["world_components"]
        .as_array()
        .ok_or_else(|| bad("verified analytic occurrence list missing"))?
    {
        if row["shape"]["kind"] == "rect_prism" {
            actual.insert(
                (
                    row["instance"]
                        .as_str()
                        .ok_or_else(|| bad("instance identity"))?
                        .to_owned(),
                    row["definition_body"]
                        .as_str()
                        .ok_or_else(|| bad("body identity"))?
                        .to_owned(),
                ),
                bounds(&row["shape"])?,
            );
        }
    }
    verify_native(plan, &actual, cp)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn request(analytic: bool) -> Value {
        json!({"schema":if analytic {"tomoai.component-layout/2"} else {"tomoai.component-layout/1"},"destination":"new_isolated_checkpoint","units":"mm","building_key":"door-test","evidence":{"kind":"explicit_concept"},
            "materials":[{"key":"wall","rgb":[180,180,170]},{"key":"frame","rgb":[75,75,75]},{"key":"leaf","rgb":[140,100,70]}],
            "prototypes":[],"instances":[],"hosted_door_families":[{"family_id":FAMILY_ID,"key":"entry","wall_size_mm":[4000,250,3000],"opening_x_mm":1000,
                "clear_width_mm":1000,"clear_height_mm":2000,"frame_width_mm":125,"frame_depth_mm":250,"frame_offset_mm":0,"leaf_depth_mm":125,"leaf_clearance_mm":0,
                "hinge_side":"left","swing_toward":"positive_y","wall_material":"wall","frame_material":"frame","leaf_material":"leaf",
                "occurrences":[{"key":"first","group":"floor-one","origin_mm":[0,0,0]},{"key":"second","group":"floor-one","origin_mm":[4500,0,0]}]}]})
    }
    fn prepare(r: &Value, analytic: bool) -> Result<Value> {
        let raw = serde_json::to_vec(r).unwrap();
        if analytic {
            crate::component_layout_analytic::prepare_analytic_component_layout(&raw)
        } else {
            crate::component_layout::prepare_component_layout(&raw)
        }
    }
    #[test]
    fn threshold_free_door_recipe_compiles_both_layouts() {
        for analytic in [false, true] {
            let mut r = request(analytic);
            let p = prepare(&r, analytic).unwrap();
            assert_eq!(p["world_components"].as_array().unwrap().len(), 14);
            let binding = &p["single_leaf_door_families"]["families"][0]["bindings"][0];
            assert_eq!(
                binding["rough_opening_mm"],
                rect([1000, 0, 0], [1250, 250, 2125])
            );
            assert_eq!(
                binding["frame_net_aperture_mm"],
                rect([1125, 0, 0], [1000, 250, 2000])
            );
            r["hosted_door_families"][0]["clear_width_mm"] = json!(1125);
            r["hosted_door_families"][0]["clear_height_mm"] = json!(2125);
            let changed = prepare(&r, analytic).unwrap();
            assert_eq!(changed["world_components"].as_array().unwrap().len(), 14);
            assert_eq!(
                changed["single_leaf_door_families"]["families"][0]["bindings"][0]
                    ["rough_opening_mm"],
                rect([1000, 0, 0], [1375, 250, 2250])
            );
        }
    }
    #[test]
    #[ignore = "requires actual pinned local native carrier"]
    fn actual_native_door_family_two_dimensions() {
        let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_NATIVE_CLI").unwrap());
        let pin = std::env::var("TOMOAI_NATIVE_SHA256").unwrap();
        let out = std::path::PathBuf::from(std::env::var_os("TOMOAI_DOOR_NATIVE_OUT").unwrap());
        std::fs::create_dir(&out).unwrap();
        for (i, analytic) in [false, true].into_iter().enumerate() {
            let mut r = request(analytic);
            if i == 0 {
                let d = &mut r["hosted_door_families"][0];
                d["wall_size_mm"] = json!([4000, 240, 3000]);
                d["clear_width_mm"] = json!(900);
                d["clear_height_mm"] = json!(2100);
                d["frame_width_mm"] = json!(50);
                d["frame_depth_mm"] = json!(100);
                d["frame_offset_mm"] = json!(70);
                d["leaf_depth_mm"] = json!(40);
                d["leaf_clearance_mm"] = json!(3);
            } else {
                r["hosted_door_families"][0]["clear_width_mm"] = json!(1125);
                r["hosted_door_families"][0]["clear_height_mm"] = json!(2125);
                r["hosted_door_families"][0]["wall_axis"] = json!("positive_y");
                r["hosted_door_families"][0]["hinge_side"] = json!("right");
                r["hosted_door_families"][0]["swing_toward"] = json!("negative_y");
            }
            let mut mcp = crate::mcp::LocalAgentMcp::default();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            mcp.exchange(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"native-door-proof","version":"1"}}})).unwrap(),deadline).unwrap();
            mcp.exchange(
                br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
                deadline,
            )
            .unwrap();
            let msg = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":if analytic{"tomoai_prepare_analytic_component_layout"}else{"tomoai_prepare_component_layout"},"arguments":r}});
            let reply = mcp
                .exchange(&serde_json::to_vec(&msg).unwrap(), deadline)
                .unwrap()
                .unwrap();
            let envelope: Value = serde_json::from_slice(&reply).unwrap();
            assert_ne!(envelope["result"]["isError"], true, "{envelope}");
            let p = envelope["result"]["structuredContent"].clone();
            let binding = json!({"tool":if analytic{"analytic_component_layout"}else{"component_layout"},"source_evidence":{"state":"explicit_concept"}});
            let result = crate::reference_runner::run_agent_draft(
                &p,
                &binding,
                &native,
                &pin,
                &out.join(format!("door-{i}")),
            )
            .unwrap();
            assert_eq!(result["state"], "isolated_native_document_verified");
            assert_eq!(
                result["single_leaf_door_family_proof"]["verified_host_door_pairs"],
                2
            );
            assert_eq!(result["actual_occurrence_bounds_checked"], 14);
            assert_eq!(
                result["single_leaf_door_family_proof"]["threshold_present"],
                false
            );
            assert_eq!(result["project_write_authorized"], false);
        }
    }
}
