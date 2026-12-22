//! Editable native TOMO3D Blueprint graph for cardinal wall centerlines.
//! The graph, not an AI-authored script, owns the adjustable wall thickness.
//! Generation is pure; no associative update of a previously baked document
//! is claimed. Exact evaluation belongs to TOMO3D's level-bake carrier.
use crate::{
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
pub const MAX_INPUT: usize = 128 * 1024;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Thickness {
    key: String,
    #[serde(default = "default_thickness")]
    value_mm: i64,
    min_mm: i64,
    max_mm: i64,
}
fn default_thickness() -> i64 {
    240
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Wall {
    key: String,
    start_mm: [i64; 2],
    end_mm: [i64; 2],
    base_mm: i64,
    height_mm: i64,
    thickness_key: String,
    levels_mm: Vec<i64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Req {
    schema: String,
    name: String,
    thickness_controls: Vec<Thickness>,
    walls: Vec<Wall>,
    /// Optional direct, already-authorized user parameter change to the same
    /// graph recipe. IDs and all baseline/height/level inputs stay the same.
    #[serde(default)]
    overrides_mm: BTreeMap<String, i64>,
}
fn key(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}
fn m(n: i64) -> f64 {
    n as f64 / 1000.
}
fn float(n: f64) -> Value {
    json!({"kind":"Float","value":n})
}
fn node(id: &str, kind: &str, xy: [i64; 2], params: Value, label: &str) -> Value {
    json!({"id":id,"kind":kind,"position":xy,"params":params,"label":label})
}
fn wire(id: String, n: &str, p: &str, m: &str, q: &str) -> Value {
    json!({"id":id,"from_node":n,"from_pin":p,"to_node":m,"to_pin":q})
}
fn bounded(v: i64) -> bool {
    v.unsigned_abs() <= 1_000_000
}
pub fn prepare(bytes: &[u8]) -> Result<Value> {
    let v =
        strict_json_bounded(bytes, MAX_INPUT).map_err(|_| bad("strict wall blueprint input"))?;
    if !v.is_object()
        || !["thickness_controls", "walls"].iter().all(|k| {
            v[k].as_array()
                .is_some_and(|r| r.iter().all(Value::is_object))
        })
    {
        return Err(bad("named wall controls and centerlines required"));
    }
    let mut r: Req = serde_json::from_value(v).map_err(|_| bad("invalid wall blueprint fields"))?;
    if r.schema != "tomoai.parametric-wall-blueprint/1"
        || !key(&r.name)
        || r.thickness_controls.is_empty()
        || r.thickness_controls.len() > 8
        || r.walls.is_empty()
        || r.walls.len() > 8
    {
        return Err(bad("wall blueprint version/name/budget"));
    }
    r.thickness_controls.sort_by(|a, b| a.key.cmp(&b.key));
    r.walls.sort_by(|a, b| a.key.cmp(&b.key));
    let mut controls = BTreeMap::new();
    let mut nodes = vec![];
    let mut wires = vec![];
    let mut outputs = vec![];
    let mut bindings = vec![];
    let mut idset = BTreeSet::new();
    let mut count = 0;
    for (i, c) in r.thickness_controls.iter_mut().enumerate() {
        if !key(&c.key)
            || controls.contains_key(&c.key)
            || c.min_mm < 20
            || c.max_mm > 1000
            || c.min_mm >= c.max_mm
            || !(c.min_mm..=c.max_mm).contains(&c.value_mm)
        {
            return Err(bad("invalid thickness control range"));
        }
        if let Some(v) = r.overrides_mm.remove(&c.key) {
            if !(c.min_mm..=c.max_mm).contains(&v) {
                return Err(bad("thickness override outside slider range"));
            }
            c.value_mm = v;
        }
        let id = format!("thickness-{}", c.key);
        let conv = format!("metres-{}", c.key);
        nodes.push(node(&id,"input.float_slider",[0,i as i64*140],json!({"value":float(c.value_mm as f64),"min":float(c.min_mm as f64),"max":float(c.max_mm as f64)}),&format!("{} thickness (mm)",c.key)));
        nodes.push(node(
            &conv,
            "math.div",
            [220, i as i64 * 140],
            json!({"b":float(1000.)}),
            "mm to metres",
        ));
        wires.push(wire(format!("convert-{}", c.key), &id, "value", &conv, "a"));
        controls.insert(c.key.clone(), (c.value_mm, conv, id));
    }
    if !r.overrides_mm.is_empty() {
        return Err(bad("unknown slider override"));
    }
    for (i, w) in r.walls.iter().enumerate() {
        if !key(&w.key)
            || !idset.insert(w.key.clone())
            || w.start_mm
                .iter()
                .chain(w.end_mm.iter())
                .chain([&w.base_mm, &w.height_mm])
                .any(|&x| !bounded(x))
            || !(100..=20000).contains(&w.height_mm)
            || w.levels_mm.is_empty()
            || w.levels_mm.len() > 16
            || w.levels_mm.iter().any(|&z| !bounded(z))
            || w.levels_mm.windows(2).any(|z| z[1] <= z[0])
        {
            return Err(bad("invalid centerline, height or level order"));
        }
        count += w.levels_mm.len();
        if count > 64 {
            return Err(bad("wall occurrence budget"));
        }
        let dx = w.end_mm[0] - w.start_mm[0];
        let dy = w.end_mm[1] - w.start_mm[1];
        let length = match (dx, dy) {
            (0, y) if y != 0 => y.abs(),
            (x, 0) if x != 0 => x.abs(),
            _ => {
                return Err(bad(
                    "only nondegenerate cardinal centerlines currently exact",
                ))
            }
        };
        if length < 100 || length > 1_000_000 {
            return Err(bad("wall length outside concept bound"));
        }
        let &(thick, ref conv, ref control) = controls
            .get(&w.thickness_key)
            .ok_or_else(|| bad("missing thickness control"))?;
        // The authored centerline has the original XY baseline and a derived
        // mid-height Z rail; sweep_rect uses symmetric width and depth.
        let z = m(w.base_mm) + m(w.height_mm) / 2.;
        let name = format!("wall-{}", w.key);
        let axis = format!("axis-{}", w.key);
        let stack = format!("stack-{}", w.key);
        let pt = |p: [i64; 2]| json!({"kind":"Vec3","value":{"x":m(p[0]),"y":m(p[1]),"z":z}});
        nodes.push(node(
            &axis,
            "curve.line",
            [430, i as i64 * 140 + 50],
            json!({"start":pt(w.start_mm),"end":pt(w.end_mm)}),
            "Fixed XY baseline (mid-height rail)",
        ));
        nodes.push(node(&name,"solid.sweep_rect",[650,i as i64*140],json!({"depth":float(m(w.height_mm)),"up":{"kind":"Vec3","value":{"x":0.,"y":0.,"z":1.}}}),&format!("Wall {} (symmetric centerline)",w.key)));
        wires.push(wire(
            format!("wall-axis-{}", w.key),
            &axis,
            "curve",
            &name,
            "curve",
        ));
        wires.push(wire(
            format!("wall-thickness-{}", w.key),
            conv,
            "result",
            &name,
            "width",
        ));
        let levels = w
            .levels_mm
            .iter()
            .map(|z| format!("{}", m(*z)))
            .collect::<Vec<_>>()
            .join(",");
        nodes.push(node(
            &stack,
            "arch.level_stack",
            [870, i as i64 * 140],
            json!({"levels_csv":{"kind":"String","value":levels}}),
            "Floor occurrences",
        ));
        wires.push(wire(
            format!("stack-{}", w.key),
            &name,
            "geometry",
            &stack,
            "geometry",
        ));
        let ids = w
            .levels_mm
            .iter()
            .enumerate()
            .map(|(k, _)| format!("wall-{}-level-{k:02}", w.key))
            .collect::<Vec<_>>();
        outputs.push(json!({"node":stack,"body_ids":ids}));
        bindings.push(json!({"wall_key":w.key,"wall_node":name,"stack_node":stack,"slider_node":control,"centerline_start_mm":w.start_mm,"centerline_end_mm":w.end_mm,"base_mm":w.base_mm,"height_mm":w.height_mm,"levels_mm":w.levels_mm,"thickness_mm":thick,"symmetric_offset_each_side_mm":thick as f64/2.,"body_ids":ids,"thickness_basis":"explicit_editable_concept_not_survey"}));
    }
    if nodes.len() * outputs.len() > 256 {
        return Err(bad("native selected-output graph work budget"));
    }
    let graph = json!({"version":"1","name":r.name,"description":"Fixed cardinal wall baselines; adjustable thickness in mm; native exact bake candidate","nodes":nodes,"wires":wires});
    // The desktop/ordinary evaluator needs explicit viewport outputs. The
    // exact CLI carrier accepts pure nodes only; the native plan is the same
    // graph minus those preview-only sink nodes.
    let mut display = graph.clone();
    for (i, w) in r.walls.iter().enumerate() {
        let id = format!("preview-{}", w.key);
        let stack = format!("stack-{}", w.key);
        display["nodes"].as_array_mut().unwrap().push(node(
            &id,
            "output.viewport",
            [1090, i as i64 * 140],
            json!({"name":{"kind":"String","value":w.key}}),
            "Wall preview",
        ));
        display["wires"].as_array_mut().unwrap().push(wire(
            format!("preview-{}", w.key),
            &stack,
            "geometry",
            &id,
            "geometry",
        ));
    }

    Ok(
        json!({"schema":"tomoai.parametric-wall-blueprint-plan/1","graph":display,"controls":r.thickness_controls,"wall_bindings":bindings,
 "native_bake_plan":{"schema":"tomo.cli.level-bake/1","expected_revision":0,"graph":graph,"outputs":outputs},
 "parameter_change_requires_no_model_call":true,"actual_model_calls":0,"actual_geometry_generated":false,"live_associative_document_update_implemented":false,
 "scope":"cardinal_straight_walls_without_joined_corners_or_openings","execution_authorized":false}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Value {
        json!({"schema":"tomoai.parametric-wall-blueprint/1","name":"apartment","thickness_controls":[{"key":"outer","min_mm":100,"max_mm":400},{"key":"inner","value_mm":200,"min_mm":100,"max_mm":400}],"walls":[{"key":"north","start_mm":[0,0],"end_mm":[6000,0],"base_mm":0,"height_mm":3000,"thickness_key":"outer","levels_mm":[0,3300]},{"key":"east","start_mm":[6000,1000],"end_mm":[6000,5000],"base_mm":0,"height_mm":3000,"thickness_key":"inner","levels_mm":[0,3300]}]})
    }
    #[test]
    fn one_thickness_slider_changes_without_rewriting_baseline_or_other_graph_nodes() {
        let mut q = fixture();
        let a = prepare(q.to_string().as_bytes()).unwrap();
        q["overrides_mm"] = json!({"outer":200});
        let b = prepare(q.to_string().as_bytes()).unwrap();
        assert_eq!(a["graph"]["wires"], b["graph"]["wires"]);
        let aa = a["graph"]["nodes"].as_array().unwrap();
        let bb = b["graph"]["nodes"].as_array().unwrap();
        assert_eq!(aa.iter().zip(bb).filter(|(a, b)| a != b).count(), 1);
        assert_eq!(a["wall_bindings"][1]["symmetric_offset_each_side_mm"], 120.);
        assert_eq!(b["wall_bindings"][1]["symmetric_offset_each_side_mm"], 100.);
        assert_eq!(a["wall_bindings"][0], b["wall_bindings"][0]);
        assert_eq!(
            a["wall_bindings"][1]["body_ids"],
            b["wall_bindings"][1]["body_ids"]
        );
    }
    #[test]
    fn rejects_diagonal_or_zero_wall_outside_slider_and_unknown_control() {
        let mut q = fixture();
        q["walls"][0]["end_mm"] = json!([6000, 1]);
        assert!(prepare(q.to_string().as_bytes()).is_err());
        q = fixture();
        q["overrides_mm"] = json!({"outer":999});
        assert!(prepare(q.to_string().as_bytes()).is_err());
        q = fixture();
        q["overrides_mm"] = json!({"unknown":200});
        assert!(prepare(q.to_string().as_bytes()).is_err());
    }
}

/// Closed MCP input contract; bounds are also enforced independently in
/// prepare, not delegated to JSON-schema clients.
pub fn schema() -> Value {
    let int = json!({"type":"integer","minimum":-1000000,"maximum":1000000});
    let pair = json!({"type":"array","minItems":2,"maxItems":2,"items":int});
    let key = json!({"type":"string","minLength":1,"maxLength":32,"pattern":"^[a-z0-9-]+$"});
    let thick = json!({"type":"integer","minimum":20,"maximum":1000});
    json!({"type":"object","additionalProperties":false,
 "required":["schema","name","thickness_controls","walls"],
 "properties":{"schema":{"const":"tomoai.parametric-wall-blueprint/1"},"name":key,
 "thickness_controls":{"type":"array","minItems":1,"maxItems":8,"items":{"type":"object","additionalProperties":false,"required":["key","min_mm","max_mm"],"properties":{"key":key,"value_mm":thick,"min_mm":thick,"max_mm":thick}}},
 "walls":{"type":"array","minItems":1,"maxItems":8,"items":{"type":"object","additionalProperties":false,"required":["key","start_mm","end_mm","base_mm","height_mm","thickness_key","levels_mm"],"properties":{"key":key,"start_mm":pair,"end_mm":pair,"base_mm":int,"height_mm":{"type":"integer","minimum":100,"maximum":20000},"thickness_key":key,"levels_mm":{"type":"array","minItems":1,"maxItems":16,"items":int}}}},
 "overrides_mm":{"type":"object","propertyNames":key,"additionalProperties":thick,"maxProperties":8}}})
}
