//! Two same-direction flights and intermediate landing as one closed native
//! simple-profile extrusion. The sloped underside belongs to the main body;
//! optional tread/landing finishes are separate material bodies, not the stair structure.
use crate::{
    simple_profile::MAX_POINTS,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
pub const FAMILY_ID: &str = "continuous_stair_plate/1";
const LIMIT: i64 = 1_000_000_000;
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Direction {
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
    riser_counts: [i64; 2],
    #[serde(default, skip_serializing_if = "both_false")]
    terminal_riser_at_landing: [bool; 2],
    intermediate_rise_mm: i64,
    tread_depths_mm: [i64; 2],
    clear_width_mm: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plate_width_mm: Option<i64>,
    platform_length_mm: i64,
    slab_vertical_thickness_mm: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    flight_vertical_thicknesses_mm: Option<[i64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    landing_vertical_thickness_mm: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    flight_underside_endpoints_z_mm: Option<[[i64; 2]; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    nominal_normal_thicknesses_mm: Option<[i64; 2]>,
    finish_thickness_mm: i64,
    structure_material: String,
    finish_material: String,
    direction: Direction,
    source_basis_note: String,
    occurrences: Vec<Occurrence>,
}
fn bad(s: impl Into<String>) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn key(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 16
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn dim(v: i64) -> bool {
    (1..=LIMIT).contains(&v)
}
fn both_false(v: &[bool; 2]) -> bool {
    !v[0] && !v[1]
}
pub(crate) fn false_flag(v: &bool) -> bool {
    !*v
}
/// A terminal riser rises onto a separate landing, not an extra tread.
pub(crate) fn physical_tread_count(count: i64, terminal: bool) -> Result<i64> {
    let n = count - i64::from(terminal);
    if n < 1 {
        return Err(bad(
            "terminal landing riser requires at least one physical tread",
        ));
    }
    Ok(n)
}
pub(crate) fn final_riser_height(count: i64, height: i64, terminal: bool) -> i64 {
    if terminal {
        height - height * (count - 1) / count
    } else {
        0
    }
}
pub(crate) fn plate_width(clear: i64, authored: Option<i64>) -> Result<i64> {
    let width = authored.unwrap_or(clear);
    if !dim(width) || width < clear {
        return Err(bad(
            "structural plate width must be no smaller than the declared clear width",
        ));
    }
    Ok(width)
}
/// Signed underside elevations relative to the flight's lower finished datum.
/// Explicit endpoints are geometry; a nominal normal thickness is provenance
/// and never implicitly converted to or rounded into a vertical thickness.
pub(crate) fn flight_underside(
    base: i64,
    rise: i64,
    terminal_height: i64,
    finish: i64,
    shared: i64,
    vertical: Option<i64>,
    endpoints: Option<[i64; 2]>,
    nominal_normal: Option<i64>,
) -> Result<[i64; 2]> {
    if vertical.is_some_and(|v| !dim(v))
        || nominal_normal.is_some_and(|v| !dim(v))
        || (nominal_normal.is_some() && vertical.is_none() && endpoints.is_none())
    {
        return Err(bad("explicit vertical thickness or underside endpoints required; nominal normal thickness is not converted"));
    }
    let section = if let Some(z) = endpoints {
        if z.iter().any(|x| x.unsigned_abs() > LIMIT as u64) {
            return Err(bad("explicit underside section exceeds source domain"));
        }
        z.map(|x| x + base)
    } else {
        let thickness = vertical.unwrap_or(shared);
        // Preserve the old arrival-datum construction when no independent
        // vertical section was provided.
        let end = rise
            - if vertical.is_some() {
                terminal_height
            } else {
                0
            };
        [base - finish - thickness, base + end - finish - thickness]
    };
    if section[0] >= base - finish || section[1] >= base + rise - terminal_height - finish {
        return Err(bad("actual underside leaves no positive flight end section; provide source section geometry"));
    }
    Ok(section)
}
pub(crate) fn mapped(dir: Direction, points: &[[i64; 2]]) -> (usize, Vec<[i64; 2]>) {
    let (axis, sign) = match dir {
        Direction::PositiveY => (0, 1),
        Direction::NegativeY => (0, -1),
        Direction::PositiveX => (1, 1),
        Direction::NegativeX => (1, -1),
    };
    (
        axis,
        points
            .iter()
            .map(|p| {
                if axis == 0 {
                    [sign * p[0], p[1]]
                } else {
                    [p[1], sign * p[0]]
                }
            })
            .collect(),
    )
}
/// Shared exact integer tread stations. The declared rise is preserved; only
/// individual risers distribute any integer-mm remainder deterministically.
pub(crate) fn flight_treads(
    count: i64,
    depth: i64,
    start: i64,
    base: i64,
    height: i64,
    finish: i64,
) -> Vec<(i64, i64, i64, i64, i64)> {
    let mut prev = base;
    (1..=count)
        .map(|i| {
            let top = base + height * i / count;
            let x = start + (i - 1) * depth;
            let end = x + depth;
            let rise = top - prev;
            prev = top;
            (x, end, top - finish, top, rise)
        })
        .collect()
}
fn part(f: &Family, name: String, material: &str, points: &[[i64; 2]]) -> Result<Value> {
    let (axis, outline) = mapped(f.direction, points);
    let normalized = crate::simple_profile::SimpleOutline::try_from(outline).map_err(bad)?;
    Ok(
        json!({"key":name,"role":"other","material":material,"basis":"explicit_concept_assumption","photo_region_note":f.source_basis_note,"shape":{"kind":"simple_profile_prism","origin_mm":[0,0,0],"axis":axis,"outline_mm":normalized,"depth_mm":plate_width(f.clear_width_mm,f.plate_width_mm)?},"repeats":[]}),
    )
}
pub(crate) fn schema() -> Value {
    let obj = |p: Value| {
        let keys = p.as_object().unwrap().keys().collect::<Vec<_>>();
        json!({"type":"object","properties":p,"required":keys,"additionalProperties":false})
    };
    let key = json!({"type":"string","pattern":"^[a-z0-9-]{1,16}$"});
    let dim = |min: i64| json!({"type":"integer","minimum":min,"maximum":LIMIT});
    let pair = |items: Value| json!({"type":"array","minItems":2,"maxItems":2,"items":items});
    let mut result = json!({"type":"array","minItems":1,"description":"Default continuous solid stair plate: two same-direction cardinal flights and integral intermediate platform with sloped underside. By default riser counts also count physical treads. An explicitly terminal riser reaches a landing instead and does not add a tread. Intermediate rise=0 distributes total integer mm across all risers. Slab thickness is vertical; finish is optional tread/landing surface. No automatic structural or accessibility certification.","items":obj(json!({"family_id":{"const":FAMILY_ID},"key":key,"total_rise_mm":dim(1),"riser_counts":pair(dim(1)),"intermediate_rise_mm":dim(0),"tread_depths_mm":pair(dim(1)),"clear_width_mm":dim(1),"platform_length_mm":dim(1),"slab_vertical_thickness_mm":dim(1),"finish_thickness_mm":dim(0),"structure_material":key,"finish_material":key,"direction":{"enum":["positive_x","negative_x","positive_y","negative_y"]},"source_basis_note":{"type":"string","minLength":1,"maxLength":256},"occurrences":{"type":"array","minItems":1,"items":obj(json!({"key":key,"group":key,"origin_mm":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"integer","minimum":-LIMIT,"maximum":LIMIT}}}))}}))});
    result["items"]["properties"]["terminal_riser_at_landing"] = pair(
        json!({"type":"boolean","default":false,"description":"One flag per flight; true means the final riser is at the arrival landing, not a physical tread."}),
    );
    result["items"]["properties"]["plate_width_mm"] = dim(1);
    result["items"]["properties"]["flight_vertical_thicknesses_mm"] = pair(dim(1));
    result["items"]["properties"]["landing_vertical_thickness_mm"] = dim(1);
    result["items"]["properties"]["flight_underside_endpoints_z_mm"] = pair(pair(
        json!({"type":"integer","minimum":-LIMIT,"maximum":LIMIT,"description":"Signed underside start/end Z relative to the corresponding flight lower finished datum."}),
    ));
    result["items"]["properties"]["nominal_normal_thicknesses_mm"] = pair(dim(1));
    result
}
pub(crate) fn catalog_entry() -> Value {
    json!({"family_id":FAMILY_ID,"version":1,"default_stair_family":true,"source":"self_authored_builtin","display_name":"Continuous two-flight stair plate with intermediate landing","parameter_schema":schema()["items"],"native_compiler":"tomoai_prepare_analytic_component_layout / stair_plate_families","native_representation":"single_closed_concave_profile_extrusion_plus_optional_finish_bodies","native_blueprint_binding_persisted":false,"regenerate_from_parameter_recipe":true,"code_compliance_verified":false})
}
pub(crate) fn expand(v: &mut Value) -> Result<Option<Value>> {
    let Some(raw) = v
        .as_object_mut()
        .and_then(|o| o.remove("stair_plate_families"))
    else {
        return Ok(None);
    };
    let families: Vec<Family> =
        serde_json::from_value(raw).map_err(|e| bad(format!("stair_plate_families: {e}")))?;
    if families.is_empty() || v["evidence"] != json!({"kind":"explicit_concept"}) {
        return Err(bad("stair plate families require explicit concept"));
    }
    let mut protos = Vec::new();
    let mut instances = Vec::new();
    let mut receipts = Vec::new();
    for f in families {
        let material = |k: &str| {
            key(k)
                && v["materials"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|r| r["key"] == k))
        };
        if f.family_id != FAMILY_ID
            || !key(&f.key)
            || !material(&f.structure_material)
            || !material(&f.finish_material)
            || f.source_basis_note.trim().is_empty()
            || f.source_basis_note.len() > 256
            || f.occurrences.is_empty()
        {
            return Err(bad(
                "invalid continuous stair family identity, materials, source basis or placement",
            ));
        }
        let [n1, n2] = f.riser_counts;
        let [d1, d2] = f.tread_depths_mm;
        if !dim(n1)
            || !dim(n2)
            || !dim(d1)
            || !dim(d2)
            || !dim(f.total_rise_mm)
            || !dim(f.clear_width_mm)
            || !dim(f.platform_length_mm)
            || !dim(f.slab_vertical_thickness_mm)
            || !(0..=LIMIT).contains(&f.finish_thickness_mm)
            || !(0..=f.total_rise_mm).contains(&f.intermediate_rise_mm)
            || 2 * (n1 + n2) + 8 > MAX_POINTS as i64
        {
            return Err(bad(
                "continuous stair dimensions or simple-profile boundary budget",
            ));
        }
        let total = f.total_rise_mm;
        let mid = if f.intermediate_rise_mm == 0 {
            total * n1 / (n1 + n2)
        } else {
            f.intermediate_rise_mm
        };
        if mid < n1 || total - mid < n2 {
            return Err(bad(
                "positive risers require a consistent intermediate level",
            ));
        }
        let [terminal1, terminal2] = f.terminal_riser_at_landing;
        let [t1, t2] = [
            physical_tread_count(n1, terminal1)?,
            physical_tread_count(n2, terminal2)?,
        ];
        let width = plate_width(f.clear_width_mm, f.plate_width_mm)?;
        let last1 = final_riser_height(n1, mid, terminal1);
        let last2 = final_riser_height(n2, total - mid, terminal2);
        let shared = f.slab_vertical_thickness_mm;
        let finish = f.finish_thickness_mm;
        let landing = f.landing_vertical_thickness_mm.unwrap_or(shared);
        if !dim(landing) {
            return Err(bad("invalid landing vertical thickness"));
        }
        let section = |i, base, rise, terminal| {
            flight_underside(
                base,
                rise,
                terminal,
                finish,
                shared,
                f.flight_vertical_thicknesses_mm.map(|v| v[i]),
                f.flight_underside_endpoints_z_mm.map(|v| v[i]),
                f.nominal_normal_thicknesses_mm.map(|v| v[i]),
            )
        };
        let lower = section(0, 0, mid, last1)?;
        let upper = section(1, mid, total - mid, last2)?;
        let landing_bottom = mid - finish - landing;
        if lower[1].max(landing_bottom) >= mid - finish - last1
            || upper[0].max(landing_bottom) >= mid - finish
        {
            return Err(bad("source flight and platform are not positively connected; use independent flight/landing profiles and actual support instead of a single continuous body"));
        }
        let run1 = t1 * d1;
        let platform_end = run1 + f.platform_length_mm;
        let run = platform_end + t2 * d2;
        if run > LIMIT || f.slab_vertical_thickness_mm + f.finish_thickness_mm + total > LIMIT {
            return Err(bad("continuous stair envelope exceeds layout domain"));
        }
        let mut points = vec![[0, -finish]];
        let mut parts = Vec::new();
        let mut risers = Vec::new();
        for (index, (count, treads, depth, start, base, height)) in [
            (n1, t1, d1, 0, 0, mid),
            (n2, t2, d2, platform_end, mid, total - mid),
        ]
        .into_iter()
        .enumerate()
        {
            if start != 0 {
                points.push([start, base - finish]);
            }
            for (step, (x, end, z, top, riser)) in
                flight_treads(count, depth, start, base, height, finish)
                    .into_iter()
                    .enumerate()
            {
                risers.push(riser);
                if step >= treads as usize {
                    continue;
                }
                points.extend([[x, z], [end, z]]);
                if finish > 0 {
                    parts.push(part(
                        &f,
                        format!("finish-{:03}", risers.len()),
                        &f.finish_material,
                        &[[x, z], [end, z], [end, top], [x, top]],
                    )?);
                }
            }
            // The integral intermediate platform itself owns the last rise.
            if index == 0 && terminal1 {
                points.push([run1, mid - finish]);
            }
        }
        if finish > 0 {
            let z = mid - finish;
            parts.push(part(
                &f,
                "platform-finish".into(),
                &f.finish_material,
                &[
                    [run1, z],
                    [platform_end, z],
                    [platform_end, mid],
                    [run1, mid],
                ],
            )?);
        }
        // One lower line per incline and one horizontal intermediate landing underside.
        let mut underside = vec![
            [0, lower[0]],
            [run1, lower[1]],
            [run1, landing_bottom],
            [platform_end, landing_bottom],
            [platform_end, upper[0]],
            [run, upper[1]],
        ];
        underside.dedup();
        points.extend(underside.iter().rev().copied());
        parts.push(part(
            &f,
            "continuous-plate".into(),
            &f.structure_material,
            &points,
        )?);
        let (axis, sign) = match f.direction {
            Direction::PositiveY => (0, 1),
            Direction::NegativeY => (0, -1),
            Direction::PositiveX => (1, 1),
            Direction::NegativeX => (1, -1),
        };
        let min_z = lower[0]
            .min(lower[1])
            .min(upper[0])
            .min(upper[1])
            .min(landing_bottom);
        let mut min = [0, 0, min_z];
        let mut extent = [width, width, total - last2 - min_z];
        let run_axis = 1 - axis;
        extent[run_axis] = run;
        if sign < 0 {
            min[run_axis] = -run;
        }
        protos.push(json!({"key":f.key,"local_min_mm":min,"extent_mm":extent,"parts":parts,"protected_voids":[]}));
        let mut datums = Vec::new();
        for o in &f.occurrences {
            if !key(&o.key)
                || !key(&o.group)
                || o.origin_mm.iter().any(|x| !(-LIMIT..=LIMIT).contains(x))
            {
                return Err(bad("invalid stair plate occurrence"));
            }
            let z = o.origin_mm[2];
            if z + total > LIMIT {
                return Err(bad("upper stair datum exceeds domain"));
            }
            instances.push(
                json!({"key":o.key,"prototype":f.key,"group":o.group,"origin_mm":o.origin_mm}),
            );
            datums.push(json!({"key":o.key,"lower_elevation_mm":z,"intermediate_elevation_mm":z+mid,"upper_elevation_mm":z+total}));
        }
        let mut receipt = json!({"family_id":FAMILY_ID,"prototype":f.key,"parameter_recipe":f,"riser_heights_mm":risers,"intermediate_rise_mm":mid,"total_run_mm":run,"placement_datums":datums,"continuous_primary_body_count":1,"primary_material_shape":"single_closed_simple_profile","underside_profile_run_z_mm":underside,"native_blueprint_binding_persisted":false,"regenerate_from_parameter_recipe":true,"structural_or_code_compliance_verified":false});
        if terminal1
            || terminal2
            || f.plate_width_mm.is_some()
            || f.flight_vertical_thicknesses_mm.is_some()
            || f.landing_vertical_thickness_mm.is_some()
            || f.flight_underside_endpoints_z_mm.is_some()
        {
            receipt["physical_tread_counts"] = json!([t1, t2]);
            receipt["nominal_upper_rise_mm"] = json!(total);
            receipt["highest_authored_tread_elevation_mm"] = json!(total - last2);
            receipt["plate_width_mm"] = json!(width);
            receipt["upper_landing_authored_by_family"] = json!(false);
        }
        receipts.push(receipt);
    }
    v["prototypes"]
        .as_array_mut()
        .ok_or_else(|| bad("analytic prototypes array required"))?
        .extend(protos);
    v["instances"]
        .as_array_mut()
        .ok_or_else(|| bad("analytic instances array required"))?
        .extend(instances);
    Ok(Some(
        json!({"schema":"tomoai.stair-plate-family-plan/1","families":receipts,"actual_geometry_generated":false,"project_write_authorized":false}),
    ))
}
