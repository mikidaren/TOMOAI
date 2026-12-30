//! Two explicit opposing sloped stair flights and a genuine common landing.
//! The logical stair preserves its native members and source datums. A connected
//! walking surface is nominal geometry, never a structural/accessibility claim.
use crate::{
    simple_profile::{SimpleOutline, MAX_POINTS},
    stair_plate_family::{
        false_flag, final_riser_height, flight_treads, flight_underside, mapped,
        physical_tread_count, plate_width, Direction,
    },
    types::{ErrorCode, Fault, Result},
    window_family::{native_family_instance, Bounds},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
pub const FAMILY_ID: &str = "switchback_stair_plate/1";
const LIMIT: i64 = 1_000_000_000;
const TOL: f64 = 1e-8;
type P = [i64; 3];
type Q = [i64; 2];
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Flight {
    direction: Direction,
    origin_xy_mm: Q,
    rise_mm: i64,
    riser_count: i64,
    #[serde(default, skip_serializing_if = "false_flag")]
    terminal_riser_at_landing: bool,
    tread_depth_mm: i64,
    clear_width_mm: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plate_width_mm: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    flight_vertical_thickness_mm: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    underside_endpoints_z_mm: Option<Q>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    nominal_normal_thickness_mm: Option<i64>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Platform {
    origin_xy_mm: Q,
    size_xy_mm: Q,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SlabOpening {
    slab_instance_key: String,
    slab_part_key: String,
    hole_index: usize,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct TerminalSupport {
    flight_index: usize,
    support_instance_key: String,
    support_part_key: String,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Occurrence {
    key: String,
    group: String,
    origin_mm: P,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    upper_slab_opening: Option<SlabOpening>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    terminal_supports: Vec<TerminalSupport>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Family {
    family_id: String,
    key: String,
    flights: [Flight; 2],
    platform: Platform,
    slab_vertical_thickness_mm: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    landing_vertical_thickness_mm: Option<i64>,
    finish_thickness_mm: i64,
    structure_material: String,
    finish_material: String,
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
fn direction(d: Direction) -> (usize, i64) {
    match d {
        Direction::PositiveX => (0, 1),
        Direction::NegativeX => (0, -1),
        Direction::PositiveY => (1, 1),
        Direction::NegativeY => (1, -1),
    }
}
fn start3(origin: Q) -> P {
    [origin[0], origin[1], 0]
}
fn rect_part(f: &Family, key: &str, mat: &str, origin: P, size: Q, depth: i64) -> Value {
    json!({"key":key,"role":"other","material":mat,"basis":"explicit_concept_assumption","photo_region_note":f.source_basis_note,"repeats":[],"shape":{"kind":"planar_plate_prism","origin_mm":origin,"profile":{"outer_mm":[[0,0],[size[0],0],[size[0],size[1]],[0,size[1]]],"holes_mm":[]},"depth_mm":depth}})
}
fn flight_part(f: &Family, fl: &Flight, key: &str, mat: &str, points: &[Q]) -> Result<Value> {
    let (axis, ring) = mapped(fl.direction, points);
    let outline = SimpleOutline::try_from(ring).map_err(bad)?;
    Ok(
        json!({"key":key,"role":"other","material":mat,"basis":"explicit_concept_assumption","photo_region_note":f.source_basis_note,"repeats":[],"shape":{"kind":"simple_profile_prism","origin_mm":start3(fl.origin_xy_mm),"axis":axis,"outline_mm":outline,"depth_mm":plate_width(fl.clear_width_mm,fl.plate_width_mm)?}}),
    )
}
pub(crate) fn schema() -> Value {
    let obj = |p: Value| {
        let req = p.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        json!({"type":"object","additionalProperties":false,"required":req,"properties":p})
    };
    let key = json!({"type":"string","pattern":"^[a-z0-9-]{1,16}$"});
    let dim = json!({"type":"integer","minimum":1,"maximum":LIMIT});
    let xy = json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":-LIMIT,"maximum":LIMIT}});
    let mut occurrence = obj(
        json!({"key":key,"group":key,"origin_mm":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"integer","minimum":-LIMIT,"maximum":LIMIT}}}),
    );
    occurrence["properties"]["upper_slab_opening"] = obj(
        json!({"slab_instance_key":key,"slab_part_key":key,"hole_index":{"type":"integer","minimum":0}}),
    );
    occurrence["properties"]["terminal_supports"] = json!({"type":"array","minItems":1,"maxItems":2,"items":obj(json!({"flight_index":{"type":"integer","minimum":0,"maximum":1},"support_instance_key":key,"support_part_key":key}))});
    let mut result = json!({"type":"array","minItems":1,"description":"Two opposing cardinal flights and explicit common landing; origins are longitudinal start station and lower transverse edge. Separate closed native structural parts in one logical stair; optional binding to an existing upper slab hole. By default risers count physical treads; an explicit terminal landing riser adds no tread. Supply plate width separately only when actual material width is known. Do not infer direction, rise, landing or clearance from tread marks alone.","items":obj(json!({"family_id":{"const":FAMILY_ID},"key":key,"flights":{"type":"array","minItems":2,"maxItems":2,"items":obj(json!({"direction":{"enum":["positive_x","negative_x","positive_y","negative_y"]},"origin_xy_mm":xy,"rise_mm":dim,"riser_count":dim,"tread_depth_mm":dim,"clear_width_mm":dim}))},"platform":obj(json!({"origin_xy_mm":xy,"size_xy_mm":{"type":"array","minItems":2,"maxItems":2,"items":dim}})),"slab_vertical_thickness_mm":dim,"finish_thickness_mm":{"type":"integer","minimum":0,"maximum":LIMIT},"structure_material":key,"finish_material":key,"source_basis_note":{"type":"string","minLength":1,"maxLength":256},"occurrences":{"type":"array","minItems":1,"items":occurrence}}))});
    let flight = &mut result["items"]["properties"]["flights"]["items"]["properties"];
    flight["terminal_riser_at_landing"] = json!({"type":"boolean","default":false,"description":"Final riser belongs at the arrival landing, no final physical tread."});
    flight["plate_width_mm"] = json!({"type":"integer","minimum":1,"maximum":LIMIT,"description":"Explicit material plate width, default clear_width_mm."});
    flight["flight_vertical_thickness_mm"] = json!({"type":"integer","minimum":1,"maximum":LIMIT,"description":"Explicit vertical thickness; terminal end anchored below the last physical tread, not the nominal arriving floor."});
    flight["underside_endpoints_z_mm"] = json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":-LIMIT,"maximum":LIMIT},"description":"Explicit signed underside start/end elevations relative to lower finished datum."});
    flight["nominal_normal_thickness_mm"] = json!({"type":"integer","minimum":1,"maximum":LIMIT,"description":"Source note only; no implicit thickness conversion. Explicit vertical thickness or underside endpoints required."});
    result["items"]["properties"]["landing_vertical_thickness_mm"] =
        json!({"type":"integer","minimum":1,"maximum":LIMIT});
    result
}
pub(crate) fn catalog_entry() -> Value {
    json!({"family_id":FAMILY_ID,"version":1,"source":"self_authored_builtin","display_name":"Opposing two-flight stair with shared platform","parameter_schema":schema()["items"],"native_compiler":"tomoai_prepare_analytic_component_layout / switchback_stair_families","native_representation":"two continuous closed sloped stair plates plus one closed common platform, optional separate finishes","regenerate_from_parameter_recipe":true,"structural_verified":false})
}
fn body_id(p: &str, k: &str) -> String {
    format!("p{}-{}-{}-000-000-000", p.len(), p, k)
}
pub(crate) fn expand(v: &mut Value) -> Result<Option<Value>> {
    let Some(raw) = v
        .as_object_mut()
        .and_then(|o| o.remove("switchback_stair_families"))
    else {
        return Ok(None);
    };
    let rows: Vec<Family> =
        serde_json::from_value(raw).map_err(|e| bad(format!("switchback_stair_families: {e}")))?;
    if rows.is_empty() || v["evidence"] != json!({"kind":"explicit_concept"}) {
        return Err(bad("switchback stair needs explicit concept parameters"));
    }
    let mut protos = vec![];
    let mut instances = vec![];
    let mut receipts = vec![];
    for f in rows {
        let mat = |k: &str| {
            key(k)
                && v["materials"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|r| r["key"] == k))
        };
        if f.family_id != FAMILY_ID
            || !key(&f.key)
            || !mat(&f.structure_material)
            || !mat(&f.finish_material)
            || f.source_basis_note.trim().is_empty()
            || f.source_basis_note.len() > 256
            || f.occurrences.is_empty()
            || !dim(f.slab_vertical_thickness_mm)
            || !(0..=LIMIT).contains(&f.finish_thickness_mm)
            || f.platform.size_xy_mm.iter().any(|n| !dim(*n))
            || f.platform
                .origin_xy_mm
                .iter()
                .any(|v| v.unsigned_abs() > LIMIT as u64)
        {
            return Err(bad(
                "switchback stair identity, source basis, material or dimensions",
            ));
        }
        let [a, b] = &f.flights;
        let (axis, sign) = direction(a.direction);
        let (other_axis, other_sign) = direction(b.direction);
        let t = 1 - axis;
        if axis != other_axis || sign != -other_sign {
            return Err(bad(
                "switchback requires two explicit opposing flight directions",
            ));
        }
        let mut runs = [0; 2];
        let mut tread_counts = [0; 2];
        let mut terminal_heights = [0; 2];
        let mut widths = [0; 2];
        for (i, fl) in f.flights.iter().enumerate() {
            if !dim(fl.rise_mm)
                || !dim(fl.riser_count)
                || fl.rise_mm < fl.riser_count
                || !dim(fl.tread_depth_mm)
                || !dim(fl.clear_width_mm)
                || fl.riser_count > (MAX_POINTS as i64 - 4) / 2
                || fl
                    .origin_xy_mm
                    .iter()
                    .any(|v| v.unsigned_abs() > LIMIT as u64)
            {
                return Err(bad(
                    "switchback flight positive riser/tread/width or source position",
                ));
            }
            tread_counts[i] = physical_tread_count(fl.riser_count, fl.terminal_riser_at_landing)?;
            terminal_heights[i] =
                final_riser_height(fl.riser_count, fl.rise_mm, fl.terminal_riser_at_landing);
            widths[i] = plate_width(fl.clear_width_mm, fl.plate_width_mm)?;
            runs[i] = tread_counts[i] * fl.tread_depth_mm;
            if runs[i] > LIMIT {
                return Err(bad("switchback run exceeds world domain"));
            }
        }
        let mid = a.rise_mm;
        let total = mid + b.rise_mm;
        let slab = f.slab_vertical_thickness_mm;
        let finish = f.finish_thickness_mm;
        let landing = f.landing_vertical_thickness_mm.unwrap_or(slab);
        if !dim(landing) {
            return Err(bad("invalid landing vertical thickness"));
        }
        let section = |i: usize, base| {
            let fl = &f.flights[i];
            flight_underside(
                base,
                fl.rise_mm,
                terminal_heights[i],
                finish,
                slab,
                fl.flight_vertical_thickness_mm,
                fl.underside_endpoints_z_mm,
                fl.nominal_normal_thickness_mm,
            )
        };
        let sections = [section(0, 0)?, section(1, mid)?];
        let landing_z = [mid - finish - landing, mid - finish];
        let contacts = [
            [
                sections[0][1].max(landing_z[0]),
                landing_z[1] - terminal_heights[0],
            ],
            [sections[1][0].max(landing_z[0]), landing_z[1]],
        ];
        let independent_sections = f.landing_vertical_thickness_mm.is_some()
            || f.flights.iter().any(|fl| {
                fl.flight_vertical_thickness_mm.is_some()
                    || fl.underside_endpoints_z_mm.is_some()
                    || fl.nominal_normal_thickness_mm.is_some()
            });
        if total + slab + finish > LIMIT {
            return Err(bad("switchback vertical envelope exceeds world domain"));
        }
        let platform_hi: Q =
            std::array::from_fn(|i| f.platform.origin_xy_mm[i] + f.platform.size_xy_mm[i]);
        let shared = if sign > 0 {
            f.platform.origin_xy_mm[axis]
        } else {
            platform_hi[axis]
        };
        let end = a.origin_xy_mm[axis] + sign * runs[0];
        let intervals: [Q; 2] = std::array::from_fn(|i| {
            let start = f.flights[i].origin_xy_mm[t];
            [start, start + widths[i]]
        });
        if end != shared
            || b.origin_xy_mm[axis] != shared
            || intervals
                .iter()
                .any(|[lo, hi]| *lo < f.platform.origin_xy_mm[t] || *hi > platform_hi[t])
            || intervals[0][0].max(intervals[1][0]) < intervals[0][1].min(intervals[1][1])
        {
            return Err(bad("both flights must meet same platform edge with distinct transverse spans fully supported by explicit platform"));
        }
        let mut parts = vec![];
        let mut authored_member_roles = Vec::new();
        let mut flight_receipts = vec![];
        let mut lo = [
            f.platform.origin_xy_mm[0],
            f.platform.origin_xy_mm[1],
            sections
                .iter()
                .flatten()
                .copied()
                .min()
                .unwrap()
                .min(landing_z[0]),
        ];
        let mut hi = [platform_hi[0], platform_hi[1], total - terminal_heights[1]];
        for (i, fl) in f.flights.iter().enumerate() {
            let base = if i == 0 { 0 } else { mid };
            let run = runs[i];
            let name = format!("flight-{}", i + 1);
            let role = if i == 0 { "flight_1" } else { "flight_2" };
            let mut points = vec![[0, base - finish]];
            let mut risers = vec![];
            let mut stations = vec![];
            for (j, (x, end, z, top, riser)) in flight_treads(
                fl.riser_count,
                fl.tread_depth_mm,
                0,
                base,
                fl.rise_mm,
                finish,
            )
            .into_iter()
            .enumerate()
            {
                risers.push(riser);
                if j >= tread_counts[i] as usize {
                    continue;
                }
                points.extend([[x, z], [end, z]]);
                stations.push(json!({"start_mm":x,"end_mm":end,"tread_elevation_mm":top}));
                if finish > 0 {
                    let finish_key = format!("f{}-finish-{:03}", i + 1, j + 1);
                    authored_member_roles.push(json!({"definition_body":body_id(&f.key,&finish_key),"role":role,"material_role":"finish"}));
                    parts.push(flight_part(
                        &f,
                        fl,
                        &finish_key,
                        &f.finish_material,
                        &[[x, z], [end, z], [end, top], [x, top]],
                    )?);
                }
            }
            points.extend([[run, sections[i][1]], [0, sections[i][0]]]);
            parts.push(flight_part(&f, fl, &name, &f.structure_material, &points)?);
            authored_member_roles.push(json!({"definition_body":body_id(&f.key,&name),"role":role,"material_role":"structure"}));
            let (_, sgn) = direction(fl.direction);
            let finish_axis = fl.origin_xy_mm[axis] + sgn * run;
            lo[axis] = lo[axis].min(fl.origin_xy_mm[axis].min(finish_axis));
            hi[axis] = hi[axis].max(fl.origin_xy_mm[axis].max(finish_axis));
            lo[t] = lo[t].min(intervals[i][0]);
            hi[t] = hi[t].max(intervals[i][1]);
            let mut receipt = json!({"part_key":name,"definition_body":body_id(&f.key,&name),"base_elevation_mm":base,"top_elevation_mm":base+fl.rise_mm,"riser_heights_mm":risers,"tread_stations":stations,"run_mm":run,"direction":fl.direction,"shared_end_plane_axis":axis,"shared_end_plane_mm":shared,"shared_width_interval_mm":intervals[i]});
            if fl.terminal_riser_at_landing || fl.plate_width_mm.is_some() || independent_sections {
                receipt["physical_tread_count"] = json!(tread_counts[i]);
                receipt["terminal_riser_at_landing"] = json!(fl.terminal_riser_at_landing);
                receipt["highest_authored_tread_elevation_mm"] =
                    json!(base + fl.rise_mm - terminal_heights[i]);
                receipt["plate_width_mm"] = json!(widths[i]);
                if independent_sections || (i == 0 && fl.terminal_riser_at_landing) {
                    receipt["platform_contact_z_mm"] = if contacts[i][0] < contacts[i][1] {
                        json!(contacts[i])
                    } else {
                        Value::Null
                    };
                    receipt["underside_endpoints_z_mm"] = json!(sections[i].map(|z| z - base));
                }
                if fl.terminal_riser_at_landing {
                    receipt["terminal_end_plane_mm"] = json!(finish_axis);
                    receipt["terminal_structure_z_mm"] = json!([
                        sections[i][1],
                        base + fl.rise_mm - finish - terminal_heights[i]
                    ]);
                }
                if i == 1 && fl.terminal_riser_at_landing {
                    receipt["upper_landing_authored_by_family"] = json!(false);
                }
            }
            flight_receipts.push(receipt);
        }
        let p = f.platform.origin_xy_mm;
        authored_member_roles.push(json!({"definition_body":body_id(&f.key,"platform"),"role":"landing","material_role":"structure"}));
        parts.push(rect_part(
            &f,
            "platform",
            &f.structure_material,
            [p[0], p[1], landing_z[0]],
            f.platform.size_xy_mm,
            landing,
        ));
        if finish > 0 {
            authored_member_roles.push(json!({"definition_body":body_id(&f.key,"platform-finish"),"role":"landing","material_role":"finish"}));
            parts.push(rect_part(
                &f,
                "platform-finish",
                &f.finish_material,
                [p[0], p[1], mid - finish],
                f.platform.size_xy_mm,
                finish,
            ));
        }
        let extent: P = std::array::from_fn(|i| hi[i] - lo[i]);
        protos.push(json!({"key":f.key,"local_min_mm":lo,"extent_mm":extent,"parts":parts,"protected_voids":[]}));
        let mut placements = vec![];
        for o in &f.occurrences {
            if !key(&o.key)
                || !key(&o.group)
                || o.origin_mm.iter().any(|v| v.unsigned_abs() > LIMIT as u64)
            {
                return Err(bad("switchback occurrence identity or placement"));
            }
            instances.push(
                json!({"key":o.key,"prototype":f.key,"group":o.group,"origin_mm":o.origin_mm}),
            );
            let mut placement = json!({"instance_key":o.key,"origin_mm":o.origin_mm,"lower_elevation_mm":o.origin_mm[2],"platform_elevation_mm":o.origin_mm[2]+mid,"upper_elevation_mm":o.origin_mm[2]+total,"upper_slab_opening":o.upper_slab_opening});
            let mut seen = [false; 2];
            for support in &o.terminal_supports {
                if support.flight_index > 1
                    || !f.flights[support.flight_index].terminal_riser_at_landing
                    || seen[support.flight_index]
                    || !key(&support.support_instance_key)
                    || !key(&support.support_part_key)
                {
                    return Err(bad("explicit terminal support must identify one terminal flight and one authored body"));
                }
                seen[support.flight_index] = true;
            }
            if !o.terminal_supports.is_empty() {
                placement["terminal_supports"] = json!(o.terminal_supports);
            }
            placements.push(placement);
        }
        receipts.push(json!({"family_id":FAMILY_ID,"prototype":f.key,"parameter_recipe":f,"flights":flight_receipts,"platform_body":body_id(&f.key,"platform"),"placement_datums":placements,"shared_plane_axis":axis,"shared_plane_mm":shared,"shared_platform_contact_z_mm":landing_z,"logical_stair_native_primary_bodies":3,"authored_member_roles":authored_member_roles,"single_topological_body":false,"source_dimensions_inferred":false,"structural_or_code_compliance_verified":false}));
    }
    v["prototypes"]
        .as_array_mut()
        .ok_or_else(|| bad("prototypes array"))?
        .extend(protos);
    v["instances"]
        .as_array_mut()
        .ok_or_else(|| bad("instances array"))?
        .extend(instances);
    Ok(Some(
        json!({"schema":"tomoai.switchback-stair-plate-plan/1","families":receipts,"actual_geometry_generated":false}),
    ))
}
fn arr(v: &Value) -> Result<&[Value]> {
    v.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| bad("native stair array"))
}
fn st(v: &Value) -> Result<&str> {
    v.as_str().ok_or_else(|| bad("native stair ID"))
}
fn xyz(v: &Value) -> Result<[f64; 3]> {
    Ok([
        v["x"].as_f64().ok_or_else(|| bad("native x"))?,
        v["y"].as_f64().ok_or_else(|| bad("native y"))?,
        v["z"].as_f64().ok_or_else(|| bad("native z"))?,
    ])
}
fn triple(v: &Value) -> Result<P> {
    serde_json::from_value(v.clone()).map_err(|_| bad("stair source vector"))
}
fn graph(cp: &Value) -> Result<&Value> {
    if cp["schema"] == "tomo.native-checkpoint-context/1" {
        return cp
            .get("document_graph")
            .filter(|g| g["schema"] == "tomo.document-graph/1")
            .ok_or_else(|| bad("native stair document graph"));
    }
    arr(&cp["edits"])?
        .iter()
        .rev()
        .filter_map(|e| e.get("document"))
        .find(|g| g["schema"] == "tomo.document-graph/1")
        .ok_or_else(|| bad("native stair document graph"))
}
fn one<'a>(g: &'a Value, table: &str, k: &str, w: &str) -> Result<&'a Value> {
    let mut rows = arr(&g[table])?.iter().filter(|r| r[k] == w);
    let row = rows
        .next()
        .ok_or_else(|| bad(format!("native stair {table} not found")))?;
    if rows.next().is_some() {
        return Err(bad("native stair graph identity ambiguous"));
    }
    Ok(row)
}
fn placed_body(g: &Value, instance: &str, id: &str) -> Result<(Value, [f64; 3], Value)> {
    let i = one(g, "instances", "name", instance)?;
    let obj = one(g, "objects", "name", id)?;
    let def = one(g, "definitions", "id", st(&i["definition"])?)?;
    if !arr(&def["members"])?.iter().any(|m| *m == obj["id"]) {
        return Err(bad("stair object not in actual occurrence definition"));
    }
    let raw = st(&obj["geometry"]["entity"]["archive"])?;
    let b: Value = serde_json::from_str(raw).map_err(|_| bad("native stair body archive"))?;
    let t = [
        i["metre_transform"][0][3]
            .as_f64()
            .ok_or_else(|| bad("instance X"))?,
        i["metre_transform"][1][3]
            .as_f64()
            .ok_or_else(|| bad("instance Y"))?,
        i["metre_transform"][2][3]
            .as_f64()
            .ok_or_else(|| bad("instance Z"))?,
    ];
    let o = xyz(&b["placement"]["origin"])?;
    let shift = std::array::from_fn(|k| o[k] + t[k]);
    Ok((
        b,
        shift,
        json!({"body_id":id,"native_object_uuid":obj["id"],"native_definition_uuid":def["id"],"native_instance_uuid":i["id"]}),
    ))
}
fn loop_points(b: &Value, offset: [f64; 3], id: &str) -> Result<Vec<[f64; 3]>> {
    let l = one(b, "loops", "id", id)?;
    arr(&l["coedges"])?
        .iter()
        .map(|co| {
            let co = one(b, "coedges", "id", st(co)?)?;
            let e = one(b, "edges", "id", st(&co["edge"])?)?;
            let v = one(
                b,
                "vertices",
                "id",
                st(&e[if co["orientation"] == "forward" {
                    "start"
                } else {
                    "end"
                }])?,
            )?;
            let p = xyz(&v["position"])?;
            Ok(std::array::from_fn(|i| p[i] + offset[i]))
        })
        .collect()
}
fn contact_face(
    b: &Value,
    offset: [f64; 3],
    axis: usize,
    plane: i64,
    cross: [i64; 2],
    z: [i64; 2],
) -> Result<Value> {
    let t = 1 - axis;
    let mut candidates = vec![];
    for f in arr(&b["faces"])? {
        if f["surface"]["kind"] != "plane" || !arr(&f["inner_loops"])?.is_empty() {
            continue;
        }
        let ring = loop_points(b, offset, st(&f["outer_loop"])?)?;
        if ring.len() < 4
            || ring
                .iter()
                .any(|p| (p[axis] - plane as f64 / 1000.).abs() > TOL)
        {
            continue;
        }
        let lo: [f64; 3] =
            std::array::from_fn(|i| ring.iter().map(|p| p[i]).fold(f64::INFINITY, f64::min));
        let hi: [f64; 3] =
            std::array::from_fn(|i| ring.iter().map(|p| p[i]).fold(f64::NEG_INFINITY, f64::max));
        if lo[t] > cross[0] as f64 / 1000. + TOL
            || hi[t] < cross[1] as f64 / 1000. - TOL
            || lo[2] > z[0] as f64 / 1000. + TOL
            || hi[2] < z[1] as f64 / 1000. - TOL
        {
            continue;
        }
        if ![lo[t], hi[t]].into_iter().all(|u| {
            [lo[2], hi[2]].into_iter().all(|h| {
                ring.iter()
                    .any(|p| (p[t] - u).abs() <= TOL && (p[2] - h).abs() <= TOL)
            })
        }) {
            continue;
        }
        candidates.push(json!({"face_id":f["id"],"actual_world_vertices_m":ring,"actual_plane_range_m":[lo[axis],hi[axis]],"actual_cross_range_m":[lo[t],hi[t]],"actual_z_range_m":[lo[2],hi[2]]}));
    }
    if candidates.len() != 1 {
        return Err(bad(
            "actual native stair-platform rectangular contact face not uniquely present",
        ));
    }
    Ok(candidates.remove(0))
}
/// Exact current native occurrence and raw rectangular side face. Restrict this
/// witness to translation-only cardinal bodies; a transformed source requires
/// a different geometric proof, not an axis-aligned bounding-box substitute.
#[cfg(not(target_arch = "wasm32"))]
fn existing_native_occurrence_body(
    cp: &Value,
    occurrence: &Value,
) -> Result<(Value, [f64; 3], Value)> {
    let g = graph(cp)?;
    let path = arr(&occurrence["instance_path"])?;
    if path.len() != 1 {
        return Err(bad("external support must be a direct rectangular face"));
    }
    let i = one(g, "instances", "id", st(&path[0])?)?;
    let o = one(g, "objects", "id", st(&occurrence["object_id"])?)?;
    let matrix = &i["metre_transform"];
    if i["definition"] != occurrence["definition_id"]
        || matrix != &occurrence["metre_transform"]
        || !(0..3)
            .all(|r| (0..3).all(|c| matrix[r][c].as_f64() == Some(if r == c { 1. } else { 0. })))
        || matrix[3] != json!([0.0, 0.0, 0.0, 1.0])
    {
        return Err(bad("external support occurrence transform differs"));
    }
    let definition = one(g, "definitions", "id", st(&i["definition"])?)?;
    if !arr(&definition["members"])?.contains(&o["id"]) {
        return Err(bad("external support object not in actual definition"));
    }
    let body: Value = serde_json::from_str(st(&o["geometry"]["entity"]["archive"])?)
        .map_err(|_| bad("external support body archive"))?;
    let origin = xyz(&body["placement"]["origin"])?;
    let translation = [
        matrix[0][3]
            .as_f64()
            .ok_or_else(|| bad("external support X"))?,
        matrix[1][3]
            .as_f64()
            .ok_or_else(|| bad("external support Y"))?,
        matrix[2][3]
            .as_f64()
            .ok_or_else(|| bad("external support Z"))?,
    ];
    let shift = std::array::from_fn(|j| origin[j] + translation[j]);
    let identity = json!({"body_id":body["id"],"native_object_uuid":o["id"],"native_definition_uuid":definition["id"],"native_instance_uuid":i["id"]});
    if body["id"] != occurrence["source_body_id"]
        || xyz(&body["placement"]["x_axis"])? != [1., 0., 0.]
        || xyz(&body["placement"]["y_axis"])? != [0., 1., 0.]
        || xyz(&body["placement"]["normal"])? != [0., 0., 1.]
    {
        return Err(bad("external support body identity or placement differs"));
    }
    Ok((body, shift, identity))
}
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn existing_native_side_face(
    cp: &Value,
    occurrence: &Value,
    axis: usize,
    plane: i64,
    cross: [i64; 2],
    z: [i64; 2],
) -> Result<Value> {
    if axis > 1 || cross[0] >= cross[1] || z[0] >= z[1] {
        return Err(bad("external support face extent"));
    }
    let (body, shift, identity) = existing_native_occurrence_body(cp, occurrence)?;
    let face = contact_face(&body, shift, axis, plane, cross, z)?;
    if arr(&face["actual_world_vertices_m"])?.len() != 4 {
        return Err(bad(
            "external column side is not a four-corner native rectangle",
        ));
    }
    Ok(json!({"actual_occurrence":identity,"actual_contact_face":face}))
}

/// Actual rectangular side-face geometry for an isolated already-authored
/// family and existing slab/column. Raw world face vertices are preserved.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn existing_native_rectangular_side_faces(
    cp: &Value,
    occurrence: &Value,
) -> Result<Vec<Value>> {
    let (body, shift, id) = existing_native_occurrence_body(cp, occurrence)?;
    let mut rows = Vec::new();
    for f in arr(&body["faces"])? {
        if f["surface"]["kind"] != "plane" || !arr(&f["inner_loops"])?.is_empty() {
            continue;
        }
        let pts = loop_points(&body, shift, st(&f["outer_loop"])?)?;
        if pts.len() != 4 {
            continue;
        }
        let lo: [f64; 3] =
            std::array::from_fn(|i| pts.iter().map(|p| p[i]).fold(f64::INFINITY, f64::min));
        let hi: [f64; 3] =
            std::array::from_fn(|i| pts.iter().map(|p| p[i]).fold(f64::NEG_INFINITY, f64::max));
        for axis in 0..2 {
            let c = 1 - axis;
            if hi[axis] - lo[axis] > TOL || hi[c] - lo[c] <= TOL || hi[2] - lo[2] <= TOL {
                continue;
            }
            if ![lo[c], hi[c]].into_iter().all(|v| {
                [lo[2], hi[2]].into_iter().all(|z| {
                    pts.iter()
                        .any(|p| (p[c] - v).abs() <= TOL && (p[2] - z).abs() <= TOL)
                })
            }) {
                continue;
            }
            rows.push(json!({"actual_occurrence":id,"face_id":f["id"],"axis":axis,"plane_m":lo[axis],"cross_range_m":[lo[c],hi[c]],"z_range_m":[lo[2],hi[2]],"actual_world_vertices_m":pts}));
        }
    }
    Ok(rows)
}

/// Resolve the optional source-declared existing slab body, not a new invented
/// opening or a guessed nearest slab. The actual plan has already certified no
/// positive material overlap; this adds exact hole/upper-level identity.
fn slab_plan_binding(plan: &Value, occ: &Value) -> Result<Option<Value>> {
    let a = &occ["upper_slab_opening"];
    if a.is_null() {
        return Ok(None);
    }
    let slab = st(&a["slab_instance_key"])?;
    let part = st(&a["slab_part_key"])?;
    let hole = a["hole_index"]
        .as_u64()
        .ok_or_else(|| bad("upper slab hole index"))? as usize;
    let prot = arr(&plan["document_manifest_template"]["prototypes"])?
        .iter()
        .find(|p| {
            p["instances"]
                .as_array()
                .is_some_and(|rr| rr.iter().any(|i| i["key"] == slab))
        })
        .ok_or_else(|| bad("upper slab instance absent in this isolated layout"))?;
    let id = body_id(st(&prot["key"])?, part);
    let w = arr(&plan["world_components"])?
        .iter()
        .find(|w| w["instance"] == slab && w["definition_body"] == id)
        .ok_or_else(|| bad("upper slab part absent"))?;
    let shape = &w["shape"];
    if shape["kind"] != "planar_plate_prism"
        || shape.get("top_plane_mm").is_some()
        || shape.get("side_opening").is_some()
        || shape.get("axis").is_some_and(|a| a != 2)
    {
        return Err(bad(
            "linked upper slab must be horizontal native multi-ring plate",
        ));
    }
    let origin = triple(&shape["origin_mm"])?;
    let depth = shape["depth_mm"]
        .as_i64()
        .ok_or_else(|| bad("upper slab thickness"))?;
    if occ["upper_elevation_mm"] != origin[2] + depth {
        return Err(bad(
            "explicit upper slab top does not match stair upper source datum",
        ));
    }
    let ring: Vec<Q> = serde_json::from_value(
        shape["profile"]["holes_mm"]
            .get(hole)
            .cloned()
            .ok_or_else(|| bad("selected actual slab hole absent"))?,
    )
    .map_err(|_| bad("upper slab hole ring"))?;
    let world = ring
        .iter()
        .map(|q| [q[0] + origin[0], q[1] + origin[1]])
        .collect::<Vec<_>>();
    Ok(Some(
        json!({"slab_instance_key":slab,"slab_body_id":id,"source_hole_index":hole,"world_hole_xy_mm":world,"slab_bottom_mm":origin[2],"slab_top_mm":origin[2]+depth}),
    ))
}
fn support_plan_binding<'a>(plan: &'a Value, row: &Value) -> Result<(String, String, &'a Value)> {
    let instance = st(&row["support_instance_key"])?;
    let part = st(&row["support_part_key"])?;
    let proto = arr(&plan["document_manifest_template"]["prototypes"])?
        .iter()
        .find(|p| {
            p["instances"]
                .as_array()
                .is_some_and(|r| r.iter().any(|i| i["key"] == instance))
        })
        .ok_or_else(|| bad("explicit terminal support instance absent"))?;
    let id = body_id(st(&proto["key"])?, part);
    let prefix = id
        .rsplitn(4, '-')
        .nth(3)
        .ok_or_else(|| bad("terminal support body identity"))?;
    let mut rows = arr(&plan["world_components"])?.iter().filter(|w| {
        w["instance"] == instance
            && w["definition_body"]
                .as_str()
                .and_then(|name| name.rsplitn(4, '-').nth(3))
                == Some(prefix)
    });
    let support = rows
        .next()
        .ok_or_else(|| bad("explicit terminal support part absent"))?;
    if rows.next().is_some() {
        return Err(bad("terminal support part identity ambiguous"));
    }
    Ok((
        instance.into(),
        st(&support["definition_body"])?.into(),
        support,
    ))
}
pub(crate) fn verify_plan(plan: &Value) -> Result<()> {
    if let Some(f) = plan.get("switchback_stair_families") {
        for family in arr(&f["families"])? {
            for o in arr(&family["placement_datums"])? {
                slab_plan_binding(plan, o)?;
                if let Some(rows) = o.get("terminal_supports") {
                    for row in arr(rows)? {
                        if row["support_instance_key"] == o["instance_key"] {
                            return Err(bad(
                                "terminal support must be an explicit separate occurrence",
                            ));
                        }
                        support_plan_binding(plan, row)?;
                    }
                }
            }
        }
    }
    Ok(())
}
fn actual_hole(b: &Value, offset: [f64; 3], ring: &[Q], z: i64) -> Result<Value> {
    let mut found = vec![];
    for f in arr(&b["faces"])? {
        for lid in arr(&f["inner_loops"])? {
            let pts = loop_points(b, offset, st(lid)?)?;
            if pts.len() == ring.len()
                && pts.iter().all(|p| (p[2] - z as f64 / 1000.).abs() <= TOL)
                && ring.iter().all(|q| {
                    pts.iter().any(|p| {
                        (p[0] - q[0] as f64 / 1000.).abs() <= TOL
                            && (p[1] - q[1] as f64 / 1000.).abs() <= TOL
                    })
                })
            {
                found.push(json!({"actual_face_id":f["id"],"actual_hole_loop_id":lid,"actual_world_vertices_m":pts}));
            }
        }
    }
    if found.len() != 1 {
        return Err(bad(
            "linked upper slab does not contain the selected actual hole boundary",
        ));
    }
    Ok(found.remove(0))
}
pub(crate) fn verify_native(plan: &Value, cp: &Value) -> Result<Value> {
    let g = graph(cp)?;
    let mut actual = BTreeMap::<(String, String), Bounds>::new();
    for w in arr(&plan["world_components"])? {
        let lo = triple(&w["bounds_mm"]["min_mm"])?;
        let hi = triple(&w["bounds_mm"]["max_mm"])?;
        actual.insert(
            (
                st(&w["instance"])?.to_owned(),
                st(&w["definition_body"])?.to_owned(),
            ),
            (lo.map(|v| v as f64 / 1000.), hi.map(|v| v as f64 / 1000.)),
        );
    }
    let mut relations = vec![];
    for f in arr(&plan["switchback_stair_families"]["families"])? {
        let p = st(&f["prototype"])?;
        let axis = f["shared_plane_axis"]
            .as_u64()
            .ok_or_else(|| bad("stair shared axis"))? as usize;
        let t = 1 - axis;
        let plane = f["shared_plane_mm"]
            .as_i64()
            .ok_or_else(|| bad("stair shared plane"))?;
        let z: Q = serde_json::from_value(f["shared_platform_contact_z_mm"].clone())
            .map_err(|_| bad("stair platform contact Z"))?;
        for o in arr(&f["placement_datums"])? {
            let instance = st(&o["instance_key"])?;
            let origin = triple(&o["origin_mm"])?;
            let mapping = native_family_instance(g, instance, p, &actual)?;
            let (platform, platform_shift, platform_link) =
                placed_body(g, instance, st(&f["platform_body"])?)?;
            let mut contacts = vec![];
            let mut observations = vec![];
            let independent = f["parameter_recipe"]
                .get("landing_vertical_thickness_mm")
                .is_some()
                || arr(&f["parameter_recipe"]["flights"])?.iter().any(|fl| {
                    fl.get("flight_vertical_thickness_mm").is_some()
                        || fl.get("underside_endpoints_z_mm").is_some()
                        || fl.get("nominal_normal_thickness_mm").is_some()
                });
            for fl in arr(&f["flights"])? {
                let (body, shift, link) = placed_body(g, instance, st(&fl["definition_body"])?)?;
                let span: Q = serde_json::from_value(fl["shared_width_interval_mm"].clone())
                    .map_err(|_| bad("flight contact span"))?;
                let cross = span.map(|q| q + origin[t]);
                if fl.get("platform_contact_z_mm").is_some_and(Value::is_null) {
                    observations.push(json!({"flight":link,"platform":platform_link,"state":"no_positive_vertical_contact","structural_verified":false}));
                    continue;
                }
                let contact_z: Q = if let Some(own) = fl.get("platform_contact_z_mm") {
                    serde_json::from_value(own.clone())
                        .map_err(|_| bad("flight platform contact Z"))?
                } else {
                    z
                };
                let z = contact_z.map(|q| q + origin[2]);
                let plane = plane + origin[axis];
                let faces = (
                    contact_face(&body, shift, axis, plane, cross, z),
                    contact_face(&platform, platform_shift, axis, plane, cross, z),
                );
                match faces {
                    (Ok(a),Ok(b)) => {
                        contacts.push(json!({"flight":link,"platform":platform_link,"flight_face":a,"platform_face":b,"nominal_contact_area_mm2":(cross[1]-cross[0])*(z[1]-z[0]),"native_numeric_contact_tolerance_m":TOL,"raw_exact_contact_claimed":false}));
                        if independent { observations.push(json!({"flight":link,"platform":platform_link,"state":"native_rectangular_face_contact","structural_verified":false})); }
                    }
                    _ if independent => observations.push(json!({"flight":link,"platform":platform_link,"state":"no_unique_matching_native_contact_face","structural_verified":false})),
                    _ => return Err(bad("actual native stair-platform rectangular contact face not uniquely present")),
                }
            }
            let upper = if let Some(mut r) = slab_plan_binding(plan, o)? {
                let (b, shift, link) =
                    placed_body(g, st(&r["slab_instance_key"])?, st(&r["slab_body_id"])?)?;
                let ring: Vec<Q> = serde_json::from_value(r["world_hole_xy_mm"].clone())
                    .map_err(|_| bad("actual upper ring"))?;
                r["native_slab"] = link;
                r["actual_bottom_rim"] = actual_hole(
                    &b,
                    shift,
                    &ring,
                    r["slab_bottom_mm"]
                        .as_i64()
                        .ok_or_else(|| bad("slab bottom"))?,
                )?;
                r["actual_top_rim"] = actual_hole(
                    &b,
                    shift,
                    &ring,
                    r["slab_top_mm"].as_i64().ok_or_else(|| bad("slab top"))?,
                )?;
                r["verified_no_positive_nominal_stair_slab_material_overlap"] = json!(true);
                r["headroom_or_accessibility_verified"] = json!(false);
                let fl = &arr(&f["flights"])?[1];
                if fl["terminal_riser_at_landing"] == true {
                    let (flight, flight_shift, flight_link) =
                        placed_body(g, instance, st(&fl["definition_body"])?)?;
                    let span: Q = serde_json::from_value(fl["shared_width_interval_mm"].clone())
                        .map_err(|_| bad("terminal flight span"))?;
                    let mut z: Q = serde_json::from_value(fl["terminal_structure_z_mm"].clone())
                        .map_err(|_| bad("terminal flight section"))?;
                    z = z.map(|q| q + origin[2]);
                    z[0] = z[0].max(
                        r["slab_bottom_mm"]
                            .as_i64()
                            .ok_or_else(|| bad("upper slab bottom"))?,
                    );
                    z[1] = z[1].min(
                        r["slab_top_mm"]
                            .as_i64()
                            .ok_or_else(|| bad("upper slab top"))?,
                    );
                    let cross = span.map(|q| q + origin[t]);
                    let end = fl["terminal_end_plane_mm"]
                        .as_i64()
                        .ok_or_else(|| bad("terminal flight end plane"))?
                        + origin[axis];
                    r["terminal_landing_contact"] = if z[1] <= z[0] {
                        json!({"state":"no_positive_vertical_contact","structural_verified":false})
                    } else {
                        match (
                            contact_face(&flight, flight_shift, axis, end, cross, z),
                            contact_face(&b, shift, axis, end, cross, z),
                        ) {
                            (Ok(a), Ok(receiver)) => {
                                json!({"state":"native_rectangular_face_contact","flight":flight_link,"flight_face":a,"landing_face":receiver,"nominal_contact_area_mm2":(cross[1]-cross[0])*(z[1]-z[0]),"native_numeric_contact_tolerance_m":TOL,"raw_exact_contact_claimed":false,"structural_verified":false})
                            }
                            _ => {
                                json!({"state":"no_unique_matching_native_contact_face","structural_verified":false})
                            }
                        }
                    };
                }
                r
            } else {
                json!({"state":"not_source_bound_in_this_layout","headroom_or_accessibility_verified":false})
            };
            let mut relation = json!({"logical_stair":mapping,"source_datums":o,"actual_platform_connections":contacts,"upper_slab_opening":upper,"single_topological_body":false});
            // Roles are assigned at creation of each plate/finish, then
            // matched by exact verified native body identity, never inferred
            // from display names or the ordinal of a native member.
            if let Some(planned) = f.get("authored_member_roles") {
                let actual = arr(&relation["logical_stair"]["members"])?;
                let mut roles = Vec::new();
                let mut seen = std::collections::BTreeSet::new();
                for row in arr(planned)? {
                    let id = st(&row["definition_body"])?;
                    let mut members = actual.iter().filter(|m| m["body_id"] == id);
                    let member = members.next().ok_or_else(|| {
                        bad("authored stair member absent from actual native family")
                    })?;
                    if members.next().is_some() || !seen.insert(id) {
                        return Err(bad("authored stair member identity ambiguous"));
                    }
                    roles.push(json!({"body_id":member["body_id"],"object_uuid":member["object_uuid"],"instance_uuid":relation["logical_stair"]["instance_uuid"],"definition_uuid":relation["logical_stair"]["definition_uuid"],"role":row["role"],"material_role":row["material_role"]}));
                }
                if roles.len() != actual.len() {
                    return Err(bad("authored stair member role coverage differs"));
                }
                relation["actual_stair_member_roles"] = json!(roles);
            }
            if independent {
                relation["platform_connection_observations"] = json!(observations);
            }
            if let Some(rows) = o.get("terminal_supports") {
                let mut proofs = vec![];
                for row in arr(rows)? {
                    let i = row["flight_index"]
                        .as_u64()
                        .ok_or_else(|| bad("terminal support flight index"))?
                        as usize;
                    let fl = arr(&f["flights"])?
                        .get(i)
                        .ok_or_else(|| bad("terminal support flight missing"))?;
                    let (support_instance, support_id, w) = support_plan_binding(plan, row)?;
                    let (receiver, receiver_shift, receiver_link) =
                        placed_body(g, &support_instance, &support_id)?;
                    let (flight, flight_shift, flight_link) =
                        placed_body(g, instance, st(&fl["definition_body"])?)?;
                    let lo = triple(&w["bounds_mm"]["min_mm"])?;
                    let hi = triple(&w["bounds_mm"]["max_mm"])?;
                    let span: Q = serde_json::from_value(fl["shared_width_interval_mm"].clone())
                        .map_err(|_| bad("terminal support span"))?;
                    let span = span.map(|q| q + origin[t]);
                    let mut z: Q = serde_json::from_value(fl["terminal_structure_z_mm"].clone())
                        .map_err(|_| bad("terminal support section"))?;
                    z = z.map(|q| q + origin[2]);
                    let cross = [span[0].max(lo[t]), span[1].min(hi[t])];
                    z = [z[0].max(lo[2]), z[1].min(hi[2])];
                    let end = fl["terminal_end_plane_mm"]
                        .as_i64()
                        .ok_or_else(|| bad("terminal support plane"))?
                        + origin[axis];
                    let mut proof = json!({"flight_index":i,"flight":flight_link,"support":receiver_link,"structural_verified":false});
                    if cross[1] <= cross[0] || z[1] <= z[0] {
                        proof["state"] = json!("no_positive_contact_interval");
                    } else {
                        match (
                            contact_face(&flight, flight_shift, axis, end, cross, z),
                            contact_face(&receiver, receiver_shift, axis, end, cross, z),
                        ) {
                            (Ok(a), Ok(b)) => {
                                proof["state"] = json!("native_rectangular_face_contact");
                                proof["flight_face"] = a;
                                proof["support_face"] = b;
                                proof["nominal_contact_area_mm2"] =
                                    json!((cross[1] - cross[0]) * (z[1] - z[0]));
                                proof["native_numeric_contact_tolerance_m"] = json!(TOL);
                                proof["raw_exact_contact_claimed"] = json!(false);
                            }
                            _ => proof["state"] = json!("no_unique_matching_native_contact_face"),
                        }
                    }
                    proofs.push(proof);
                }
                relation["terminal_support_contacts"] = json!(proofs);
            }
            relations.push(relation);
        }
    }
    let state = if relations.iter().all(|r| {
        r["actual_platform_connections"]
            .as_array()
            .is_some_and(|a| a.len() == 2)
    }) {
        "three_structural_native_members_with_two_verified_platform_connections"
    } else {
        "three_closed_native_members_with_partial_or_unverified_platform_connections"
    };
    Ok(
        json!({"schema":"tomoai.switchback-stair-native-proof/1","state":state,"logical_stair_count":relations.len(),"native_relations":relations,"structural_or_code_compliance_verified":false,"project_write_authorized":false}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(link: bool) -> Value {
        let (flights, platform, finish) = if link {
            (
                json!([{"direction":"positive_x","origin_xy_mm":[0,0],"rise_mm":1500,"riser_count":8,"tread_depth_mm":275,"clear_width_mm":1100},{"direction":"negative_x","origin_xy_mm":[2200,1300],"rise_mm":1500,"riser_count":8,"tread_depth_mm":275,"clear_width_mm":1100}]),
                json!({"origin_xy_mm":[2200,0],"size_xy_mm":[1200,2400]}),
                0,
            )
        } else {
            (
                json!([{"direction":"negative_y","origin_xy_mm":[0,2400],"rise_mm":1440,"riser_count":8,"tread_depth_mm":300,"clear_width_mm":1200},{"direction":"positive_y","origin_xy_mm":[1500,0],"rise_mm":1360,"riser_count":7,"tread_depth_mm":300,"clear_width_mm":950}]),
                json!({"origin_xy_mm":[0,-1250],"size_xy_mm":[2450,1250]}),
                20,
            )
        };
        let mut r = json!({"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":"return-stair","evidence":{"kind":"explicit_concept"},"materials":[{"key":"concrete","rgb":[175,172,160]},{"key":"stone","rgb":[110,100,95]}],"prototypes":[],"instances":[],"switchback_stair_families":[{"family_id":FAMILY_ID,"key":"return","flights":flights,"platform":platform,"slab_vertical_thickness_mm":180,"finish_thickness_mm":finish,"structure_material":"concrete","finish_material":"stone","source_basis_note":"Generic explicit opposing flight dimensions and shared platform; no inferred source parameters.","occurrences":[{"key":"stair-a","group":"floor-a","origin_mm":[1250,375,2800]}]}]});
        if link {
            r["prototypes"] = json!([{"key":"upper-slab","local_min_mm":[-1000,-1000,-200],"extent_mm":[5400,4400,200],"parts":[{"key":"plate","role":"floor","material":"concrete","basis":"explicit_concept_assumption","photo_region_note":"Generic explicit upper slab with an actual stairwell opening.","repeats":[],"shape":{"kind":"planar_plate_prism","origin_mm":[-1000,-1000,-200],"profile":{"outer_mm":[[0,0],[5400,0],[5400,4400],[0,4400]],"holes_mm":[[[1000,1000],[4400,1000],[4400,3400],[1000,3400]]]},"depth_mm":200}}],"protected_voids":[]}]);
            r["instances"] = json!([{"key":"slab-a","prototype":"upper-slab","group":"floor-b","origin_mm":[1250,375,5800]}]);
            r["switchback_stair_families"][0]["occurrences"][0]["upper_slab_opening"] =
                json!({"slab_instance_key":"slab-a","slab_part_key":"plate","hole_index":0});
        }
        r
    }
    #[test]
    fn explicit_return_flights_and_shared_platform_plan() {
        for link in [true, false] {
            let p = crate::component_layout_analytic::prepare_analytic_component_layout(
                &serde_json::to_vec(&fixture(link)).unwrap(),
            )
            .unwrap();
            assert_eq!(
                p["switchback_stair_families"]["families"][0]
                    ["logical_stair_native_primary_bodies"],
                3
            );
            assert_eq!(
                p["world_components"].as_array().unwrap().len(),
                if link { 4 } else { 19 }
            );
            let roles = p["switchback_stair_families"]["families"][0]["authored_member_roles"]
                .as_array()
                .unwrap();
            assert_eq!(roles.len(), if link { 3 } else { 19 });
            for role in ["flight_1", "flight_2", "landing"] {
                assert_eq!(
                    roles
                        .iter()
                        .filter(|r| r["role"] == role && r["material_role"] == "structure")
                        .count(),
                    1
                );
            }
        }
    }
    #[test]
    #[ignore = "actual pinned native CLI"]
    fn actual_mcp_native_switchback_and_upper_slab() {
        let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_NATIVE_CLI").unwrap());
        let pin = std::env::var("TOMOAI_NATIVE_SHA256").unwrap();
        let out = std::path::PathBuf::from(std::env::var_os("TOMOAI_SWITCHBACK_OUT").unwrap());
        std::fs::create_dir(&out).unwrap();
        for (i, link) in [true, false].into_iter().enumerate() {
            let mut mcp = crate::mcp::LocalAgentMcp::default();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            mcp.exchange(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"native-switchback-proof","version":"1"}}})).unwrap(),deadline).unwrap();
            mcp.exchange(
                br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
                deadline,
            )
            .unwrap();
            let msg = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_prepare_analytic_component_layout","arguments":fixture(link)}});
            let reply = mcp
                .exchange(&serde_json::to_vec(&msg).unwrap(), deadline)
                .unwrap()
                .unwrap();
            let env: Value = serde_json::from_slice(&reply).unwrap();
            assert_ne!(env["result"]["isError"], true, "{env}");
            let result=crate::reference_runner::run_agent_draft(&env["result"]["structuredContent"],&json!({"tool":"analytic_component_layout","source_evidence":{"state":"explicit_concept"}}),&native,&pin,&out.join(format!("stair-{i}"))).unwrap();
            assert_eq!(result["state"], "isolated_native_document_verified");
            let proof = &result["switchback_stair_family_proof"]["native_relations"][0];
            assert_eq!(
                proof["actual_platform_connections"]
                    .as_array()
                    .unwrap()
                    .len(),
                2
            );
            if link {
                assert_eq!(
                    proof["upper_slab_opening"]
                        ["verified_no_positive_nominal_stair_slab_material_overlap"],
                    true
                );
                assert!(
                    proof["upper_slab_opening"]["actual_top_rim"]["actual_hole_loop_id"]
                        .is_string()
                );
            } else {
                assert_eq!(
                    proof["upper_slab_opening"]["state"],
                    "not_source_bound_in_this_layout"
                );
            }
        }
    }
    // Self-authored generic terminal-riser example; not a measured building.
    fn terminal_fixture() -> Value {
        let mut q = fixture(true);
        let f = &mut q["switchback_stair_families"][0];
        f["flights"] = json!([
            {"direction":"positive_x","origin_xy_mm":[0,0],"rise_mm":2145,"riser_count":13,"tread_depth_mm":260,"clear_width_mm":1030,"plate_width_mm":1080,"terminal_riser_at_landing":true},
            {"direction":"negative_x","origin_xy_mm":[3120,1300],"rise_mm":2210,"riser_count":13,"tread_depth_mm":275,"clear_width_mm":1120,"plate_width_mm":1180,"terminal_riser_at_landing":true}
        ]);
        f["platform"] = json!({"origin_xy_mm":[3120,0],"size_xy_mm":[1200,2480]});
        f["slab_vertical_thickness_mm"] = json!(250);
        let slab = &mut q["prototypes"][0];
        slab["local_min_mm"] = json!([-1000, -1000, -310]);
        slab["extent_mm"] = json!([6000, 4500, 310]);
        slab["parts"][0]["shape"] = json!({"kind":"planar_plate_prism","origin_mm":[-1000,-1000,-310],"profile":{"outer_mm":[[0,0],[6000,0],[6000,4500],[0,4500]],"holes_mm":[[[820,900],[5500,900],[5500,3600],[820,3600]]]},"depth_mm":310});
        q["instances"][0]["origin_mm"] = json!([1250, 375, 7155]);
        q
    }
    fn continuous_terminal_fixture() -> Value {
        let mut q = terminal_fixture();
        q["building_key"] = json!("straight-term");
        q["prototypes"] = json!([]);
        q["instances"] = json!([]);
        q.as_object_mut()
            .unwrap()
            .remove("switchback_stair_families");
        q["stair_plate_families"] = json!([{"family_id":"continuous_stair_plate/1","key":"straight-term","total_rise_mm":4355,"riser_counts":[13,13],"terminal_riser_at_landing":[true,true],"intermediate_rise_mm":2145,"tread_depths_mm":[260,275],"clear_width_mm":1030,"plate_width_mm":1080,"platform_length_mm":1200,"slab_vertical_thickness_mm":250,"finish_thickness_mm":0,"structure_material":"concrete","finish_material":"stone","direction":"positive_y","source_basis_note":"Generic explicit terminal risers and nominal external upper landing","occurrences":[{"key":"stair-a","group":"floor-a","origin_mm":[1250,375,2800]}]}]);
        q
    }

    #[test]
    fn terminal_risers_keep_full_rise_and_actual_treads() {
        let q = terminal_fixture();
        let p = crate::component_layout_analytic::prepare_analytic_component_layout(
            &serde_json::to_vec(&q).unwrap(),
        )
        .unwrap();
        let f = &p["switchback_stair_families"]["families"][0];
        for (i, (rise, run, width)) in [(2145, 3120, 1080), (2210, 3300, 1180)]
            .into_iter()
            .enumerate()
        {
            let fl = &f["flights"][i];
            let risers = fl["riser_heights_mm"].as_array().unwrap();
            assert_eq!(risers.len(), 13);
            assert_eq!(
                risers.iter().map(|x| x.as_i64().unwrap()).sum::<i64>(),
                rise
            );
            assert_eq!(fl["tread_stations"].as_array().unwrap().len(), 12);
            assert_eq!(fl["run_mm"], run);
            assert_eq!(fl["plate_width_mm"], width);
        }
        assert_eq!(
            f["flights"][0]["platform_contact_z_mm"],
            json!([1895, 1980])
        );
        assert_eq!(f["flights"][1]["top_elevation_mm"], 4355);
        assert_eq!(f["flights"][1]["highest_authored_tread_elevation_mm"], 4185);
        assert_eq!(f["placement_datums"][0]["upper_elevation_mm"], 7155);
        let mut too_thin = q;
        too_thin["switchback_stair_families"][0]["slab_vertical_thickness_mm"] = json!(150);
        assert!(
            crate::component_layout_analytic::prepare_analytic_component_layout(
                &serde_json::to_vec(&too_thin).unwrap()
            )
            .is_err()
        );

        let p = crate::component_layout_analytic::prepare_analytic_component_layout(
            &serde_json::to_vec(&continuous_terminal_fixture()).unwrap(),
        )
        .unwrap();
        let f = &p["stair_plate_families"]["families"][0];
        assert_eq!(f["physical_tread_counts"], json!([12, 12]));
        assert_eq!(f["total_run_mm"], 7620);
        assert_eq!(
            f["riser_heights_mm"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_i64().unwrap())
                .sum::<i64>(),
            4355
        );
        assert_eq!(f["highest_authored_tread_elevation_mm"], 4185);
    }

    #[test]
    #[ignore = "actual pinned native CLI"]
    fn actual_terminal_riser_stair_plates_and_landing() {
        let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_NATIVE_CLI").unwrap());
        let pin = std::env::var("TOMOAI_NATIVE_SHA256").unwrap();
        let out = std::path::PathBuf::from(std::env::var_os("TOMOAI_SWITCHBACK_OUT").unwrap());
        std::fs::create_dir(&out).unwrap();
        for (i, args) in [terminal_fixture(), continuous_terminal_fixture()]
            .into_iter()
            .enumerate()
        {
            let mut mcp = crate::mcp::LocalAgentMcp::default();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            mcp.exchange(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"terminal-riser-proof","version":"1"}}})).unwrap(),deadline).unwrap();
            mcp.exchange(
                br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
                deadline,
            )
            .unwrap();
            let reply=mcp.exchange(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_prepare_analytic_component_layout","arguments":args}})).unwrap(),deadline).unwrap().unwrap();
            let env: Value = serde_json::from_slice(&reply).unwrap();
            assert_ne!(env["result"]["isError"], true, "{env}");
            let result=crate::reference_runner::run_agent_draft(&env["result"]["structuredContent"],&json!({"tool":"analytic_component_layout","source_evidence":{"state":"explicit_concept"}}),&native,&pin,&out.join(format!("terminal-{i}"))).unwrap();
            assert_eq!(result["state"], "isolated_native_document_verified");
            if i == 0 {
                let proof = &result["switchback_stair_family_proof"]["native_relations"][0];
                assert_eq!(
                    proof["actual_platform_connections"]
                        .as_array()
                        .unwrap()
                        .len(),
                    2
                );
                assert_eq!(
                    proof["actual_platform_connections"][0]["nominal_contact_area_mm2"],
                    91800
                );
                assert_eq!(
                    proof["upper_slab_opening"]["terminal_landing_contact"]["state"],
                    "native_rectangular_face_contact",
                    "{proof}"
                );
                assert_eq!(
                    proof["upper_slab_opening"]["terminal_landing_contact"]
                        ["nominal_contact_area_mm2"],
                    94400
                );
            }
            std::fs::write(
                out.join(format!("terminal-{i}.result.json")),
                serde_json::to_vec(&result).unwrap(),
            )
            .unwrap();
            println!("actual terminal stair {i} native verified");
        }
    }
    fn independent_section_fixture(with_support: bool) -> Value {
        let mut q = terminal_fixture();
        let f = &mut q["switchback_stair_families"][0];
        f["landing_vertical_thickness_mm"] = json!(90);
        f["flights"][0]["underside_endpoints_z_mm"] = json!([-110, 1870]);
        f["flights"][0]["nominal_normal_thickness_mm"] = json!(95);
        f["flights"][1]["flight_vertical_thickness_mm"] = json!(120);
        if with_support {
            f["occurrences"][0]["terminal_supports"] = json!([{"flight_index":0,"support_instance_key":"beam-a","support_part_key":"member"}]);
            q["prototypes"].as_array_mut().unwrap().push(json!({"key":"end-beam","local_min_mm":[3120,0,1800],"extent_mm":[200,1080,180],"parts":[{"key":"member","role":"other","material":"concrete","basis":"explicit_concept_assumption","photo_region_note":"Self-authored geometric support test, not structural certification","repeats":[],"shape":{"kind":"planar_plate_prism","origin_mm":[3120,0,1800],"profile":{"outer_mm":[[0,0],[200,0],[200,1080],[0,1080]],"holes_mm":[]},"depth_mm":180}}],"protected_voids":[]}));
            q["instances"].as_array_mut().unwrap().push(json!({"key":"beam-a","prototype":"end-beam","group":"floor-a","origin_mm":[1250,375,2800]}));
        }
        q
    }
    fn connected_continuous_independent_fixture() -> Value {
        let mut q = continuous_terminal_fixture();
        q["stair_plate_families"][0]["flight_vertical_thicknesses_mm"] = json!([110, 120]);
        q["stair_plate_families"][0]["landing_vertical_thickness_mm"] = json!(300);
        q
    }
    #[test]
    fn independent_flight_sections_do_not_invent_landing_contact_or_convert_normal_thickness() {
        let p = crate::component_layout_analytic::prepare_analytic_component_layout(
            &serde_json::to_vec(&independent_section_fixture(true)).unwrap(),
        )
        .unwrap();
        let f = &p["switchback_stair_families"]["families"][0];
        assert!(f["flights"][0]["platform_contact_z_mm"].is_null());
        assert_eq!(
            f["flights"][0]["underside_endpoints_z_mm"],
            json!([-110, 1870])
        );
        assert_eq!(
            f["flights"][0]["terminal_structure_z_mm"],
            json!([1870, 1980])
        );
        assert_eq!(
            f["flights"][1]["platform_contact_z_mm"],
            json!([2055, 2145])
        );
        assert_eq!(
            f["parameter_recipe"]["flights"][0]["nominal_normal_thickness_mm"],
            95
        );
        let mut q = independent_section_fixture(false);
        q["switchback_stair_families"][0]["flights"][0]
            .as_object_mut()
            .unwrap()
            .remove("underside_endpoints_z_mm");
        assert!(
            crate::component_layout_analytic::prepare_analytic_component_layout(
                &serde_json::to_vec(&q).unwrap()
            )
            .is_err()
        );
        let mut continuous = connected_continuous_independent_fixture();
        assert!(
            crate::component_layout_analytic::prepare_analytic_component_layout(
                &serde_json::to_vec(&continuous).unwrap()
            )
            .is_ok()
        );
        continuous["stair_plate_families"][0]["landing_vertical_thickness_mm"] = json!(90);
        assert!(
            crate::component_layout_analytic::prepare_analytic_component_layout(
                &serde_json::to_vec(&continuous).unwrap()
            )
            .is_err()
        );
    }
    #[test]
    #[ignore = "actual pinned native CLI"]
    fn actual_independent_stair_sections_and_support_contact() {
        let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_NATIVE_CLI").unwrap());
        let pin = std::env::var("TOMOAI_NATIVE_SHA256").unwrap();
        let out = std::path::PathBuf::from(std::env::var_os("TOMOAI_SWITCHBACK_OUT").unwrap());
        std::fs::create_dir(&out).unwrap();
        for (i, q) in [
            independent_section_fixture(false),
            independent_section_fixture(true),
            connected_continuous_independent_fixture(),
        ]
        .into_iter()
        .enumerate()
        {
            let mut mcp = crate::mcp::LocalAgentMcp::default();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            mcp.exchange(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"independent-stair-proof","version":"1"}}})).unwrap(),deadline).unwrap();
            mcp.exchange(
                br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
                deadline,
            )
            .unwrap();
            let reply=mcp.exchange(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_prepare_analytic_component_layout","arguments":q}})).unwrap(),deadline).unwrap().unwrap();
            let env: Value = serde_json::from_slice(&reply).unwrap();
            assert_ne!(env["result"]["isError"], true, "{env}");
            let p = &env["result"]["structuredContent"];
            let result=crate::reference_runner::run_agent_draft(p,&json!({"tool":"analytic_component_layout","source_evidence":{"state":"explicit_concept"}}),&native,&pin,&out.join(format!("section-{i}"))).unwrap();
            assert_eq!(result["state"], "isolated_native_document_verified");
            if i < 2 {
                let relation = &result["switchback_stair_family_proof"]["native_relations"][0];
                assert_eq!(
                    relation["actual_platform_connections"]
                        .as_array()
                        .unwrap()
                        .len(),
                    1
                );
                assert_eq!(
                    relation["platform_connection_observations"][0]["state"],
                    "no_positive_vertical_contact"
                );
                if i == 1 {
                    assert_eq!(
                        relation["terminal_support_contacts"][0]["state"],
                        "native_rectangular_face_contact",
                        "{relation}"
                    );
                    assert_eq!(
                        relation["terminal_support_contacts"][0]["nominal_contact_area_mm2"],
                        118800
                    );
                    assert_eq!(
                        relation["terminal_support_contacts"][0]["structural_verified"],
                        false
                    );
                }
            }
            std::fs::write(
                out.join(format!("section-{i}.result.json")),
                serde_json::to_vec(&result).unwrap(),
            )
            .unwrap();
            println!("actual independent stair section {i} verified");
        }
    }
}
