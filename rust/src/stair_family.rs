//! Parameter-driven straight stair concept, expanded into ordinary exact
//! rectangle members. No new kernel primitive or live associative binding.
use crate::types::{ErrorCode, Fault, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const FAMILY_ID: &str = "straight_solid_stair/1";
const LIMIT: i64 = 1_000_000_000;
// Reuse the component-layout per-prototype part budget, including the landing.
const MAX_RISERS: i64 = 256;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Direction {
    PositiveX,
    NegativeX,
    PositiveY,
    NegativeY,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Occurrence {
    key: String,
    group: String,
    origin_mm: [i64; 3],
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Family {
    family_id: String,
    key: String,
    total_rise_mm: i64,
    riser_count: i64,
    tread_depth_mm: i64,
    clear_width_mm: i64,
    landing_depth_mm: i64,
    landing_thickness_mm: i64,
    direction: Direction,
    material: String,
    source_basis_note: String,
    occurrences: Vec<Occurrence>,
}
fn bad(message: impl Into<String>) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, message)
}
fn key(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 16
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn rect(f: &Family, run: i64, depth: i64, z: i64, h: i64) -> ([i64; 3], [i64; 3]) {
    match f.direction {
        Direction::PositiveX => ([run, 0, z], [depth, f.clear_width_mm, h]),
        Direction::NegativeX => ([-run - depth, 0, z], [depth, f.clear_width_mm, h]),
        Direction::PositiveY => ([0, run, z], [f.clear_width_mm, depth, h]),
        Direction::NegativeY => ([0, -run - depth, z], [f.clear_width_mm, depth, h]),
    }
}
fn part(f: &Family, name: String, r: ([i64; 3], [i64; 3])) -> Value {
    json!({"key":name,"role":"other","material":f.material,"rect":{"origin_mm":r.0,"size_mm":r.1},"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":f.source_basis_note})
}
pub(crate) fn schema() -> Value {
    let obj = |p: Value| {
        let keys = p.as_object().unwrap().keys().collect::<Vec<_>>();
        json!({"type":"object","properties":p,"required":keys,"additionalProperties":false})
    };
    let key = json!({"type":"string","pattern":"^[a-z0-9-]{1,16}$"});
    let dim = |min: i64| json!({"type":"integer","minimum":min,"maximum":LIMIT});
    json!({"type":"array","minItems":1,"description":"Reusable straight solid stair flights as an explicit adjustable concept. World origin is the lower datum at the first riser edge, width extends in the positive perpendicular axis. Exact integer mm rise distribution retains total height. Top landing optional; no automatic void, headroom, code compliance or live BIM association.","items":obj(json!({"family_id":{"const":FAMILY_ID},"key":key,"total_rise_mm":dim(1),"riser_count":{"type":"integer","minimum":1,"maximum":MAX_RISERS},"tread_depth_mm":dim(1),"clear_width_mm":dim(1),"landing_depth_mm":dim(0),"landing_thickness_mm":dim(0),"direction":{"enum":["positive_x","negative_x","positive_y","negative_y"]},"material":key,"source_basis_note":{"type":"string","minLength":1,"maxLength":256},"occurrences":{"type":"array","minItems":1,"items":obj(json!({"key":key,"group":key,"origin_mm":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"integer","minimum":-LIMIT,"maximum":LIMIT}}}))}}))})
}
pub(crate) fn catalog_entry() -> Value {
    json!({"family_id":FAMILY_ID,"version":1,"default_stair_family":false,"legacy_optional_mass_stair":true,"source":"self_authored_builtin","display_name":"Straight solid stair flight with optional top landing","parameter_schema":schema()["items"],"native_compiler":"tomoai_prepare_component_layout / stair_families","native_representation":"shared_definition_members_exact_closed_rectangular_primitives","placement":"lower_datum_cardinal_direction","native_blueprint_binding_persisted":false,"live_associative_resize_supported":false,"regenerate_from_parameter_recipe":true,"code_compliance_verified":false})
}
pub(crate) fn expand(v: &mut Value) -> Result<Option<Value>> {
    let Some(raw) = v.as_object_mut().and_then(|o| o.remove("stair_families")) else {
        return Ok(None);
    };
    let families: Vec<Family> =
        serde_json::from_value(raw).map_err(|e| bad(format!("stair_families: {e}")))?;
    if families.is_empty()
        || v["evidence"] != json!({"kind":"explicit_concept"})
        || v.get("module_repeat").is_some()
    {
        return Err(bad(
            "stair families require explicit concept and flat instances",
        ));
    }
    let mut protos = Vec::new();
    let mut instances = Vec::new();
    let mut receipts = Vec::new();
    for f in families {
        if f.family_id != FAMILY_ID
            || !key(&f.key)
            || !key(&f.material)
            || f.source_basis_note.trim().is_empty()
            || f.source_basis_note.chars().count() > 256
            || f.occurrences.is_empty()
            || !v["materials"]
                .as_array()
                .is_some_and(|a| a.iter().any(|x| x["key"] == f.material))
        {
            return Err(bad(
                "invalid stair family identity, source basis, material or placements",
            ));
        }
        let landing = f.landing_depth_mm > 0;
        if !(1..=MAX_RISERS - i64::from(landing)).contains(&f.riser_count)
            || !(f.riser_count..=LIMIT).contains(&f.total_rise_mm)
            || !(1..=LIMIT).contains(&f.tread_depth_mm)
            || !(1..=LIMIT).contains(&f.clear_width_mm)
            || !(0..=LIMIT).contains(&f.landing_depth_mm)
            || (landing && !(1..=f.total_rise_mm).contains(&f.landing_thickness_mm))
            || (!landing && f.landing_thickness_mm != 0)
        {
            return Err(bad(
                "invalid stair dimensions, riser count or optional landing thickness",
            ));
        }
        let run = f.tread_depth_mm * f.riser_count;
        let end = run + f.landing_depth_mm;
        if end > LIMIT {
            return Err(bad("stair total run exceeds ordinary layout domain"));
        }
        let mut parts = Vec::new();
        let mut risers = Vec::new();
        let mut previous = 0;
        for i in 1..=f.riser_count {
            let z = f.total_rise_mm * i / f.riser_count;
            risers.push(z - previous);
            previous = z;
            parts.push(part(
                &f,
                format!("tread-{i:03}"),
                rect(&f, (i - 1) * f.tread_depth_mm, f.tread_depth_mm, 0, z),
            ));
        }
        if landing {
            parts.push(part(
                &f,
                "landing".into(),
                rect(
                    &f,
                    run,
                    f.landing_depth_mm,
                    f.total_rise_mm - f.landing_thickness_mm,
                    f.landing_thickness_mm,
                ),
            ));
        }
        let (local_min, extent) = rect(&f, 0, end, 0, f.total_rise_mm);
        protos.push(json!({"key":f.key,"local_min_mm":local_min,"extent_mm":extent,"parts":parts,"protected_voids":[]}));
        let mut datums = Vec::new();
        for o in &f.occurrences {
            if !key(&o.key)
                || !key(&o.group)
                || o.origin_mm.iter().any(|q| !(-LIMIT..=LIMIT).contains(q))
            {
                return Err(bad("invalid stair occurrence"));
            }
            let upper = o.origin_mm[2] + f.total_rise_mm;
            if upper > LIMIT {
                return Err(bad("upper stair datum exceeds ordinary layout domain"));
            }
            instances.push(
                json!({"key":o.key,"prototype":f.key,"group":o.group,"origin_mm":o.origin_mm}),
            );
            datums.push(
                json!({"key":o.key,"lower_elevation_mm":o.origin_mm[2],"upper_elevation_mm":upper}),
            );
        }
        receipts.push(json!({"family_id":FAMILY_ID,"prototype":f.key,"parameter_recipe":f,"riser_heights_mm":risers,"flight_run_mm":run,"total_run_with_landing_mm":end,"placement_datums":datums,"native_blueprint_binding_persisted":false,"regenerate_from_parameter_recipe":true,"code_compliance_verified":false}));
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
        json!({"schema":"tomoai.stair-family-plan/1","families":receipts,"actual_geometry_generated":false,"project_write_authorized":false}),
    ))
}
