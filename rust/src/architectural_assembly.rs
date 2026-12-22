//! Source-labelled orthogonal component composition, not a second geometry
//! kernel. Output is an unexecuted isolated native batch sequence.
use crate::{
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_ASSEMBLY_BYTES: usize = 2 * 1024 * 1024;
const MAX_COMPONENTS: usize = 1024;
const BATCH_CAP: usize = 128;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    destination: String,
    #[serde(default)]
    coordinate_policy: Option<String>,
    claims: Vec<Claim>,
    families: Vec<Family>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Claim {
    id: String,
    basis: Basis,
    reference: String,
    statement: String,
}
#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Basis {
    Reported,
    ReferenceImageEstimate,
    ExplicitConceptAssumption,
}
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Role {
    Pilotis,
    Floor,
    Core,
    Wall,
    FacadeFrame,
    BalconyRail,
    Glazing,
    ColorPanel,
    Roof,
    Other,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Family {
    key: String,
    role: Role,
    origin_mm: [i64; 3],
    shape: Shape,
    repeats: Vec<Repeat>,
    claims: Vec<String>,
    appearance_hint: Appearance,
}
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Appearance {
    Concrete,
    RecessedGlazing,
    Red,
    Blue,
    Yellow,
    Green,
    Neutral,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Shape {
    Box {
        size_mm: [i64; 3],
    },
    TrapezoidPrism {
        bottom_width_mm: i64,
        top_width_mm: i64,
        depth_mm: i64,
        height_mm: i64,
    },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Repeat {
    axis: usize,
    count: u32,
    pitch_mm: i64,
}
#[derive(Serialize)]
struct Occurrence {
    id: String,
    family: String,
    role: Role,
    origin_mm: [i64; 3],
    claims: Vec<String>,
    appearance_hint: Appearance,
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn grid(v: i64, quantum: i64) -> bool {
    v.unsigned_abs() <= 1_000_000_000 && v % quantum == 0
}
fn positive(v: i64, quantum: i64) -> bool {
    v > 0 && grid(v, quantum)
}
fn m(v: i64) -> f64 {
    // v is an admitted integer in [-1e9,1e9], exactly representable as f64.
    // A single rounded division yields binary64 metres with ≤ 1e-10 m
    // absolute representation error (max |v|/1000 = 1e6 m).
    v as f64 / 1000.
}
fn pt(v: [i64; 3]) -> Value {
    json!({"x":m(v[0]),"y":m(v[1]),"z":m(v[2])})
}
fn key(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 48
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn bounded_text(s: &str, n: usize) -> bool {
    !s.trim().is_empty() && s.len() <= n && !s.chars().any(char::is_control)
}
fn shape_extent(s: &Shape, quantum: i64) -> Result<[i64; 3]> {
    let ext = match s {
        Shape::Box { size_mm } => *size_mm,
        Shape::TrapezoidPrism {
            bottom_width_mm,
            top_width_mm,
            depth_mm,
            height_mm,
        } => {
            if !positive(*bottom_width_mm, quantum)
                || bottom_width_mm >= top_width_mm
                || (top_width_mm - bottom_width_mm) % (2 * quantum) != 0
            {
                return Err(bad(
                    "trapezoid widths must be positive with centered exact-grid inset",
                ));
            }
            [*top_width_mm, *depth_mm, *height_mm]
        }
    };
    if ext.iter().any(|&x| !positive(x, quantum)) {
        return Err(bad("positive declared-grid dimensions required"));
    }
    Ok(ext)
}
fn command(id: &str, o: [i64; 3], s: &Shape) -> Value {
    let x = json!({"x":1.,"y":0.,"z":0.});
    let y = json!({"x":0.,"y":1.,"z":0.});
    let z = json!({"x":0.,"y":0.,"z":1.});
    match s {
        Shape::Box { size_mm } => {
            json!({"type":"box","id":id,"placement":{"origin":pt(o),"x_axis":x,"y_axis":y,"normal":z},"width":m(size_mm[0]),"depth":m(size_mm[1]),"height":m(size_mm[2])})
        }
        Shape::TrapezoidPrism {
            bottom_width_mm,
            top_width_mm,
            depth_mm,
            height_mm,
        } => {
            let i = (top_width_mm - bottom_width_mm) / 2;
            let p = [
                [m(i), 0.],
                [m(i + bottom_width_mm), 0.],
                [m(*top_width_mm), m(*height_mm)],
                [0., m(*height_mm)],
            ];
            let outer = (0..4)
                .map(|j| json!({"kind":"line","start":p[j],"end":p[(j+1)%4]}))
                .collect::<Vec<_>>();
            let normal = json!({"x":0.,"y":-1.,"z":0.});
            json!({"type":"extrude_profile_options","id":id,"profile":{"frame":{"origin":pt([o[0],o[1]+depth_mm,o[2]]),"x_axis":x,"y_axis":z,"normal":normal},"outer":outer,"holes":[]},"direction":normal,"distance":m(*depth_mm),"both_sides":false})
        }
    }
}
pub fn prepare_assembly(bytes: &[u8]) -> Result<Value> {
    let v = strict_json_bounded(bytes, MAX_ASSEMBLY_BYTES)
        .map_err(|_| bad("strict assembly JSON required"))?;
    if !v.is_object() || !v["claims"].is_array() || !v["families"].is_array() {
        return Err(bad("named assembly request required"));
    }
    let named_claims = v["claims"]
        .as_array()
        .is_some_and(|xs| xs.iter().all(Value::is_object));
    let named_families = v["families"].as_array().is_some_and(|xs| {
        xs.iter().all(|x| {
            x.is_object()
                && x["shape"].is_object()
                && x["repeats"]
                    .as_array()
                    .is_some_and(|r| r.iter().all(Value::is_object))
        })
    });
    if !named_claims || !named_families {
        return Err(bad("named claims, shapes, families and repeats required"));
    }
    if v.get("coordinate_policy").is_some_and(Value::is_null) {
        return Err(bad("null coordinate policy"));
    }
    let r: Request = serde_json::from_value(v).map_err(|_| bad("invalid assembly fields"))?;
    let quantum = match (r.schema.as_str(), r.coordinate_policy.as_deref()) {
        ("tomoai.arch-assembly/1", None) => 125,
        ("tomoai.arch-assembly/2", Some("integer_mm_to_binary64_m")) => 1,
        _ => return Err(bad("unsupported schema or coordinate policy")),
    };
    if r.destination != "new_isolated_checkpoint"
        || r.claims.is_empty()
        || r.claims.len() > 256
        || r.families.is_empty()
        || r.families.len() > if quantum == 1 { 1024 } else { 256 }
    {
        return Err(bad("unsupported assembly schema, destination or count"));
    }
    let mut claims = BTreeMap::new();
    for c in &r.claims {
        if !key(&c.id)
            || !bounded_text(&c.reference, 256)
            || !bounded_text(&c.statement, 1024)
            || claims.insert(c.id.as_str(), c.basis).is_some()
        {
            return Err(bad("invalid or duplicate claim"));
        }
    }
    let mut families = BTreeSet::new();
    let mut components = Vec::new();
    let mut commands = Vec::new();
    // Canonical sequence independent of input family ordering.
    let mut rows = r.families.iter().collect::<Vec<_>>();
    rows.sort_by_key(|f| &f.key);
    for f in rows {
        if !key(&f.key)
            || !families.insert(f.key.as_str())
            || f.origin_mm.iter().any(|&i| !grid(i, quantum))
            || f.claims.is_empty()
            || f.claims.len() > 16
            || f.repeats.len() > 2
        {
            return Err(bad("invalid family key, position or evidence"));
        }
        let mut refs = BTreeSet::new();
        for id in &f.claims {
            if !claims.contains_key(id.as_str()) || !refs.insert(id.as_str()) {
                return Err(bad("unknown or repeated claim reference"));
            }
        }
        // Source-reported numbers alone do not authenticate constructed shape,
        // and the first carrier is explicitly a conceptual composition.
        if !f
            .claims
            .iter()
            .any(|id| claims[id.as_str()] != Basis::Reported)
        {
            return Err(bad(
                "conceptual component requires explicit inference or assumption",
            ));
        }
        let ext = shape_extent(&f.shape, quantum)?;
        let mut repeats = f.repeats.iter().collect::<Vec<_>>();
        repeats.sort_by_key(|x| x.axis);
        if repeats.iter().any(|x| {
            x.axis >= 3
                || x.count < 2
                || x.count > 128
                || x.pitch_mm == 0
                || !grid(x.pitch_mm, quantum)
        }) || repeats.windows(2).any(|x| x[0].axis == x[1].axis)
        {
            return Err(bad("invalid orthogonal repeat"));
        }
        let counts = [
            repeats.first().map_or(1, |x| x.count),
            repeats.get(1).map_or(1, |x| x.count),
        ];
        let n = counts[0] as usize * counts[1] as usize;
        if components.len() + n > MAX_COMPONENTS {
            return Err(Fault::new(
                ErrorCode::LimitExceeded,
                "assembly component cap exceeded",
            ));
        }
        for i in 0..counts[0] {
            for j in 0..counts[1] {
                let mut o = f.origin_mm;
                for (r, k) in repeats.iter().zip([i, j]) {
                    o[r.axis] = o[r.axis]
                        .checked_add(
                            r.pitch_mm
                                .checked_mul(i64::from(k))
                                .ok_or_else(|| bad("repeat overflow"))?,
                        )
                        .ok_or_else(|| bad("repeat overflow"))?;
                }
                if (0..3).any(|k| {
                    !grid(o[k], quantum)
                        || !o[k].checked_add(ext[k]).is_some_and(|v| grid(v, quantum))
                }) {
                    return Err(bad("component extent out of range"));
                }
                let id = format!("{}-{i:03}-{j:03}", f.key);
                commands.push(command(&id, o, &f.shape));
                components.push(Occurrence {
                    id,
                    family: f.key.clone(),
                    role: f.role,
                    origin_mm: o,
                    claims: f.claims.clone(),
                    appearance_hint: f.appearance_hint,
                });
            }
        }
    }
    let batches=commands.chunks(BATCH_CAP).enumerate().map(|(i,c)|json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":i*BATCH_CAP,"commands":c})).collect::<Vec<_>>();
    let mut out = json!({"schema":"tomoai.arch-assembly-plan/1","scope":"conceptual_component_composition_not_survey","component_count":components.len(),"claims":r.claims,"components":components,"batches":batches,"execution_authorized":false,"actual_geometry_generated":false,"requires_user_confirmation":true,"multi_batch_atomic":false,"appearance_is_hint_only":true});
    if quantum == 1 {
        out["schema"] = json!("tomoai.arch-assembly-plan/2");
        out["coordinate_policy"] = json!("integer_mm_to_binary64_m");
        out["conversion_absolute_error_bound_m"] = json!(1e-10);
        out["source_measurement_accuracy_verified"] = json!(false);
    }
    Ok(out)
}

pub fn assembly_schema() -> Value {
    json!({"oneOf":[schema_for(125),schema_for(1)]})
}
fn schema_for(quantum: i64) -> Value {
    fn closed(p: Value) -> Value {
        let required = p.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        json!({"type":"object","properties":p,"required":required,"additionalProperties":false})
    }
    let id = json!({"type":"string","pattern":"^[a-z0-9-]{1,48}$"});
    let s = json!({"type":"string","minLength":1});
    let grid =
        json!({"type":"integer","minimum":-1000000000,"maximum":1000000000,"multipleOf":quantum});
    let positive =
        json!({"type":"integer","minimum":quantum,"maximum":1000000000,"multipleOf":quantum});
    let vec3 = |item: Value| json!({"type":"array","minItems":3,"maxItems":3,"items":item});
    let shape = json!({"oneOf":[
       closed(json!({"kind":{"const":"box"},"size_mm":vec3(positive.clone())})),
       closed(json!({"kind":{"const":"trapezoid_prism"},"bottom_width_mm":positive,"top_width_mm":positive,"depth_mm":positive,"height_mm":positive}))
    ]});
    let claim = closed(
        json!({"id":id,"basis":{"enum":["reported","reference_image_estimate","explicit_concept_assumption"]},"reference":s,"statement":s}),
    );
    let family = closed(
        json!({"key":id,"role":{"enum":["pilotis","floor","core","wall","facade_frame","balcony_rail","glazing","color_panel","roof","other"]},
       "origin_mm":vec3(grid.clone()),"shape":shape,
       "repeats":{"type":"array","maxItems":2,"items":closed(json!({"axis":{"type":"integer","minimum":0,"maximum":2},"count":{"type":"integer","minimum":2,"maximum":128},"pitch_mm":grid}))},
       "claims":{"type":"array","minItems":1,"maxItems":16,"uniqueItems":true,"items":id},
       "appearance_hint":{"enum":["concrete","recessed_glazing","red","blue","yellow","green","neutral"]}}),
    );
    let mut props = json!({"schema":{"const":if quantum==125 {"tomoai.arch-assembly/1"} else {"tomoai.arch-assembly/2"}},"destination":{"const":"new_isolated_checkpoint"},
       "claims":{"type":"array","minItems":1,"maxItems":256,"items":claim},"families":{"type":"array","minItems":1,"maxItems":if quantum==1 {1024} else {256},"items":family}});
    if quantum == 1 {
        props["coordinate_policy"] = json!({"const":"integer_mm_to_binary64_m"});
    }
    closed(props)
}
