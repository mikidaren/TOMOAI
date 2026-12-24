//! A self-authored rectangular fixed-window family. It expands to real
//! native box members through the existing component-layout compiler.
//! The host is four disjoint wall members, not a Boolean-cut single BRep.
use crate::types::{ErrorCode, Fault, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub const FAMILY_ID: &str = "fixed_rectangular_window/1";
const MAX_DIM: i64 = 100_000;
type V3 = [i64; 3];
type Bounds = ([f64; 3], [f64; 3]);
fn bad(message: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, message)
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Occurrence {
    key: String,
    group: String,
    origin_mm: V3,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct HostedWindow {
    family_id: String,
    key: String,
    wall_size_mm: V3,
    opening_x_mm: i64,
    sill_mm: i64,
    width_mm: i64,
    height_mm: i64,
    frame_width_mm: i64,
    frame_depth_mm: i64,
    glass_depth_mm: i64,
    wall_material: String,
    frame_material: String,
    glass_material: String,
    occurrences: Vec<Occurrence>,
}
fn key(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn positive(n: i64) -> bool {
    (1..=MAX_DIM).contains(&n)
}
fn rect(origin: V3, size: V3) -> Value {
    json!({"origin_mm":origin,"size_mm":size})
}
fn leaf(name: &str, role: &str, material: &str, origin: V3, size: V3) -> Value {
    json!({"key":name,"role":role,"material":material,"rect":rect(origin,size),
        "repeats":[],"basis":"explicit_concept_assumption",
        "photo_region_note":"Self-authored adjustable fixed-window family; not a surveyed product."})
}
fn proto(name: &str, extent: V3, parts: Vec<Value>, voids: Vec<Value>) -> Value {
    json!({"key":name,"local_min_mm":[0,0,0],"extent_mm":extent,"parts":parts,"protected_voids":voids})
}
fn placed(name: &str, prototype: &str, group: &str, origin: V3) -> Value {
    json!({"key":name,"prototype":prototype,"group":group,"origin_mm":origin})
}
fn add(a: V3, b: V3) -> Result<V3> {
    let mut p = [0; 3];
    for i in 0..3 {
        p[i] = a[i]
            .checked_add(b[i])
            .filter(|n| n.unsigned_abs() <= 1_000_000_000)
            .ok_or_else(|| bad("window family origin outside layout domain"))?;
    }
    Ok(p)
}
fn compile(f: &HostedWindow) -> Result<(Vec<Value>, Vec<Value>, Value)> {
    let [l, d, h] = f.wall_size_mm;
    let (x, z, w, v, t, fd, gd) = (
        f.opening_x_mm,
        f.sill_mm,
        f.width_mm,
        f.height_mm,
        f.frame_width_mm,
        f.frame_depth_mm,
        f.glass_depth_mm,
    );
    if f.family_id != FAMILY_ID
        || !key(&f.key, 10)
        || ![l, d, h, x, z, w, v, t, fd, gd].into_iter().all(positive)
        || ![&f.wall_material, &f.frame_material, &f.glass_material]
            .into_iter()
            .all(|s| key(s, 16))
        || x + w >= l
        || z + v >= h
        || 2 * t >= w
        || 2 * t >= v
        || fd > d
        || gd > fd
        || (d - fd) % 2 != 0
        || (fd - gd) % 2 != 0
        || !(1..=32).contains(&f.occurrences.len())
    {
        return Err(bad("fixed window requires positive bounded integer-mm dimensions, strictly interior opening, positive glazing, centered integral depths and explicit material keys"));
    }
    let host = format!("{}-host", f.key);
    let window = format!("{}-win", f.key);
    let wall = &f.wall_material;
    let frame = &f.frame_material;
    let glass = &f.glass_material;
    let y = (d - fd) / 2;
    let gy = (fd - gd) / 2;
    let wall_parts = vec![
        leaf("left", "wall", wall, [0, 0, 0], [x, d, h]),
        leaf("right", "wall", wall, [x + w, 0, 0], [l - x - w, d, h]),
        leaf("sill", "wall", wall, [x, 0, 0], [w, d, z]),
        leaf("head", "wall", wall, [x, 0, z + v], [w, d, h - z - v]),
    ];
    let window_parts = vec![
        leaf("jamb-l", "facade_frame", frame, [0, 0, 0], [t, fd, v]),
        leaf("jamb-r", "facade_frame", frame, [w - t, 0, 0], [t, fd, v]),
        leaf(
            "bottom",
            "facade_frame",
            frame,
            [t, 0, 0],
            [w - 2 * t, fd, t],
        ),
        leaf(
            "top",
            "facade_frame",
            frame,
            [t, 0, v - t],
            [w - 2 * t, fd, t],
        ),
        leaf(
            "pane",
            "glazing",
            glass,
            [t, gy, t],
            [w - 2 * t, gd, v - 2 * t],
        ),
    ];
    // A filled rough opening is NOT a protected global air volume.
    // Only the actual front/rear air gaps are protected by the usual compiler.
    let mut wall_air = Vec::new();
    if y > 0 {
        wall_air.push(rect([x, 0, z], [w, y, v]));
        wall_air.push(rect([x, y + fd, z], [w, y, v]));
    }
    let mut window_air = Vec::new();
    if gy > 0 {
        window_air.push(rect([t, 0, t], [w - 2 * t, gy, v - 2 * t]));
        window_air.push(rect([t, gy + gd, t], [w - 2 * t, gy, v - 2 * t]));
    }
    let protos = vec![
        proto(&host, [l, d, h], wall_parts, wall_air),
        proto(&window, [w, fd, v], window_parts, window_air),
    ];
    let mut instances = Vec::new();
    let mut bindings = Vec::new();
    let mut keys = BTreeSet::new();
    for occurrence in &f.occurrences {
        if !key(&occurrence.key, 10)
            || !key(&occurrence.group, 16)
            || !keys.insert(&occurrence.key)
            || occurrence
                .origin_mm
                .iter()
                .any(|x| x.unsigned_abs() > 1_000_000_000)
        {
            return Err(bad(
                "invalid or duplicate window family occurrence key/group",
            ));
        }
        let hi = format!("{}-host", occurrence.key);
        let wi = format!("{}-win", occurrence.key);
        let opening_origin = add(occurrence.origin_mm, [x, 0, z])?;
        instances.push(placed(&hi, &host, &occurrence.group, occurrence.origin_mm));
        instances.push(placed(
            &wi,
            &window,
            &occurrence.group,
            add(occurrence.origin_mm, [x, y, z])?,
        ));
        bindings.push(
            json!({"occurrence_key":occurrence.key,"host_instance":hi,"window_instance":wi,
            "group":occurrence.group,"wall_bounds_mm":rect(occurrence.origin_mm,[l,d,h]),
            "rough_opening_mm":rect(opening_origin,[w,d,v])}),
        );
    }
    Ok((
        protos,
        instances,
        json!({"family_id":FAMILY_ID,"host_prototype":host,"window_prototype":window,
        "parameter_recipe":f,"bindings":bindings,"host_representation":"four_disjoint_wall_members",
        "single_wall_boolean_cut":false,"live_associative_resize_supported":false}),
    ))
}

/// Expand an optional typed directive before the ordinary strict layout
/// parser. Existing requests and outputs without a family remain unchanged.
pub(crate) fn expand(value: &mut Value) -> Result<Option<Value>> {
    let Some(raw) = value
        .as_object_mut()
        .and_then(|o| o.remove("hosted_window_families"))
    else {
        return Ok(None);
    };
    if value["evidence"] != json!({"kind":"explicit_concept"})
        || value.get("module_repeat").is_some()
    {
        return Err(bad(
            "hosted fixed windows currently require explicit concept and flat authored instances",
        ));
    }
    let families:Vec<HostedWindow>=serde_json::from_value(raw.clone()).map_err(|_|{
        let mut fuel=16_384;
        let diagnostic=crate::component_layout::layout_schema_issue(&raw,&schema(),"$.hosted_window_families",0,&mut fuel);
        Fault::new(ErrorCode::InvalidIntent,diagnostic.unwrap_or_else(||"hosted_window_families: expected named fixed window family records with dimensions, materials and occurrences".into()))
    })?;
    if !(1..=8).contains(&families.len()) {
        return Err(bad("hosted window family count out of bounds"));
    }
    let mut protos = Vec::new();
    let mut instances = Vec::new();
    let mut receipts = Vec::new();
    for f in &families {
        let (p, i, r) = compile(f)?;
        protos.extend(p);
        instances.extend(i);
        receipts.push(r);
    }
    value["prototypes"]
        .as_array_mut()
        .ok_or_else(|| bad("prototypes must be a named array"))?
        .extend(protos);
    value["instances"]
        .as_array_mut()
        .ok_or_else(|| bad("instances must be a named array"))?
        .extend(instances);
    Ok(Some(
        json!({"schema":"tomoai.fixed-window-family-plan/1","state":"expanded_nominal_family_recipe",
        "source":"self_authored_element_definition","families":receipts,"actual_geometry_generated":false,
        "native_blueprint_binding_persisted":false,"project_write_authorized":false}),
    ))
}

/// Built-in self-authored index. Defaults are optional concept suggestions;
/// callers must explicitly choose dimensions and placements. A 3DM preview
/// may be an exchange artifact, never the parameter authority.
pub fn catalog() -> Value {
    json!({"schema":"tomoai.family-catalog/1","families":[{"family_id":FAMILY_ID,
        "version":1,"source":"self_authored_builtin","display_name":"Fixed rectangular window in wall assembly",
        "parameter_schema":schema()["items"],"suggested_concept_defaults_mm":{"width_mm":1200,"height_mm":1200,"frame_width_mm":50,"frame_depth_mm":100,"glass_depth_mm":20},
        "native_compiler":"tomoai_prepare_component_layout / hosted_window_families",
        "native_representation":"shared_definition_members_exact_closed_primitives","placement":"wall_local_zero_translation",
        "single_wall_boolean_cut":false,"live_associative_resize_supported":false,
        "3dm_reference_is_parameter_authority":false}]})
}
pub(crate) fn schema() -> Value {
    fn object(p: Value) -> Value {
        let keys = p.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        json!({"type":"object","properties":p,"required":keys,"additionalProperties":false})
    }
    let key = json!({"type":"string","pattern":"^[a-z0-9-]{1,10}$"});
    let material = json!({"type":"string","pattern":"^[a-z0-9-]{1,16}$"});
    let dim = json!({"type":"integer","minimum":1,"maximum":MAX_DIM});
    let origin = json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"integer","minimum":-1000000000,"maximum":1000000000}});
    let occurrence = object(json!({"key":key,"group":material,"origin_mm":origin}));
    json!({"type":"array","minItems":1,"maxItems":8,"description":"Reusable hosted fixed rectangular windows: select type and dimensions, not generated frame rectangles. One wall and one window Block prototype per type; repeated occurrences place the wall local zero. Use explicit concept, uncut interior opening in a four-member wall assembly. Supply ordinary prototypes/instances as [] if none; materials must exist. No live resize or single-wall Boolean claim.",
        "items":object(json!({"family_id":{"const":FAMILY_ID},"key":key,"wall_size_mm":{"type":"array","minItems":3,"maxItems":3,"items":dim},"opening_x_mm":dim,"sill_mm":dim,"width_mm":dim,"height_mm":dim,"frame_width_mm":dim,"frame_depth_mm":dim,"glass_depth_mm":dim,"wall_material":material,"frame_material":material,"glass_material":material,"occurrences":{"type":"array","minItems":1,"maxItems":32,"items":occurrence}}))})
}

pub fn family_layout_schema() -> Value {
    let full = crate::component_layout::layout_schema();
    let mut families = schema();
    families["description"] = json!("Choose indexed self-authored native family ID and explicit dimensions, material roles, and wall-local-zero placements. No arbitrary geometry.");
    json!({"type":"object","additionalProperties":false,"required":["schema","building_key","materials","families"],"properties":{"schema":{"const":"tomoai.family-layout/1"},"building_key":full["properties"]["building_key"],"materials":full["properties"]["materials"],"families":families}})
}
pub fn prepare_family_layout(raw: &[u8]) -> Result<Value> {
    let mut v = crate::request::strict_json_bounded(raw, crate::component_layout::MAX_INPUT)
        .map_err(|_| bad("strict family-layout JSON required"))?;
    let mut fuel = 8000;
    if let Some(issue) =
        crate::component_layout::layout_schema_issue(&v, &family_layout_schema(), "$", 0, &mut fuel)
    {
        return Err(bad(&issue));
    }
    let o = v
        .as_object_mut()
        .ok_or_else(|| bad("family-layout named object required"))?;
    if o.len() != 4
        || o.get("schema") != Some(&json!("tomoai.family-layout/1"))
        || !["building_key", "materials", "families"]
            .iter()
            .all(|k| o.contains_key(*k))
    {
        return Err(bad(
            "family-layout/1 requires exactly schema, building_key, materials, families",
        ));
    }
    let expanded = json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":o.remove("building_key"),"evidence":{"kind":"explicit_concept"},"materials":o.remove("materials"),"prototypes":[],"instances":[],"hosted_window_families":o.remove("families")});
    crate::component_layout::prepare_component_layout(
        &serde_json::to_vec(&expanded).map_err(|_| bad("family transport encoding"))?,
    )
}
pub(crate) fn explicit_family_only(input: &str) -> bool {
    let t = input.to_lowercase();
    [
        "family-layout/1",
        "family-only placement",
        "仅放置固定窗族",
        "只做固定窗族",
        "仅生成固定窗族",
        "只生成固定窗族",
    ]
    .iter()
    .any(|m| t.contains(m))
        && ![
            "整栋",
            "整座",
            "整层",
            "楼板",
            "屋顶",
            "楼梯",
            "门族",
            "whole building",
            "roof",
            "stair",
            "mixed architecture",
            "slab",
        ]
        .iter()
        .any(|m| t.contains(m))
}

fn bounds(v: &Value) -> Result<Bounds> {
    let o: V3 =
        serde_json::from_value(v["origin_mm"].clone()).map_err(|_| bad("family bound origin"))?;
    let s: V3 =
        serde_json::from_value(v["size_mm"].clone()).map_err(|_| bad("family bound size"))?;
    let h = add(o, s)?;
    Ok((o.map(|x| x as f64 / 1000.), h.map(|x| x as f64 / 1000.)))
}
fn volume(b: Bounds) -> f64 {
    (0..3).map(|i| b.1[i] - b.0[i]).product()
}
fn inside(a: Bounds, b: Bounds) -> bool {
    (0..3).all(|i| a.0[i] >= b.0[i] - 1e-9 && a.1[i] <= b.1[i] + 1e-9)
}
fn overlap(a: Bounds, b: Bounds) -> bool {
    (0..3).all(|i| a.1[i].min(b.1[i]) - a.0[i].max(b.0[i]) > 1e-9)
}
fn native_family_instance(
    graph: &Value,
    name: &str,
    prototype: &str,
    actual: &BTreeMap<(String, String), Bounds>,
) -> Result<Value> {
    let one = |table: &str, key: &str, want: &str| -> Result<&Value> {
        let mut rows = graph[table]
            .as_array()
            .ok_or_else(|| bad("native family graph table"))?
            .iter()
            .filter(|v| v[key].as_str() == Some(want));
        let row = rows
            .next()
            .ok_or_else(|| bad("native family graph lookup"))?;
        if rows.next().is_some() {
            return Err(bad("ambiguous native family graph lookup"));
        }
        Ok(row)
    };
    let row = one("instances", "name", name)?;
    if row["owner"]["kind"] != "model"
        || row["mode"] != "normal"
        || row["native_transform"] != row["metre_transform"]
    {
        return Err(bad("native family occurrence owner or transform"));
    }
    let def_id = row["definition"]
        .as_str()
        .ok_or_else(|| bad("native family definition ID"))?;
    let def = one("definitions", "id", def_id)?;
    if def["name"] != prototype {
        return Err(bad("native family prototype identity"));
    }
    let mut members = Vec::new();
    let mut ids = BTreeSet::new();
    for m in def["members"]
        .as_array()
        .ok_or_else(|| bad("native family member list"))?
    {
        let id = m.as_str().ok_or_else(|| bad("native family object ID"))?;
        let obj = one("objects", "id", id)?;
        if obj["owner"]["kind"] != "definition"
            || obj["owner"]["id"] != def_id
            || obj["geometry"]["kind"] != "definition_entity"
            || obj["geometry"]["entity"]["kind"] != "body"
        {
            return Err(bad("native family member ownership"));
        }
        let body: Value = serde_json::from_str(
            obj["geometry"]["entity"]["archive"]
                .as_str()
                .ok_or_else(|| bad("native family body archive"))?,
        )
        .map_err(|_| bad("native family body JSON"))?;
        let bid = body["id"]
            .as_str()
            .ok_or_else(|| bad("native family BodyId"))?
            .to_owned();
        if !ids.insert(bid.clone()) {
            return Err(bad("duplicate native family body"));
        }
        members.push(json!({"object_uuid":id,"body_id":bid}));
    }
    let observed = actual
        .keys()
        .filter(|(i, _)| i == name)
        .map(|(_, id)| id.clone())
        .collect::<BTreeSet<_>>();
    if ids != observed {
        return Err(bad("native family member coverage"));
    }
    Ok(
        json!({"instance_key":name,"instance_uuid":row["id"],"definition_uuid":def_id,"members":members}),
    )
}

/// Actual placed bounds of previously verified native closed box members.
/// The native document assembly has independently checked ownership and
/// transforms. This proof distinguishes rough aperture from fill material.
pub(crate) fn verify_native(
    plan: &Value,
    actual: &BTreeMap<(String, String), Bounds>,
    checkpoint: &Value,
) -> Result<Value> {
    let history = checkpoint["edits"]
        .as_array()
        .ok_or_else(|| bad("native family history missing"))?;
    if checkpoint["schema"] != "tomo.session-history/4"
        || checkpoint["cursor"].as_u64() != Some(history.len() as u64)
    {
        return Err(bad("native family checkpoint not at authored head"));
    }
    let graph = history
        .iter()
        .rev()
        .filter_map(|e| e.get("document"))
        .find(|g| g["schema"] == "tomo.document-graph/1")
        .ok_or_else(|| bad("native family document graph missing"))?;
    let mut native_relations = Vec::new();
    let families = plan["fixed_window_families"]["families"]
        .as_array()
        .ok_or_else(|| bad("family plan missing"))?;
    let mut checked = 0;
    let mut host_count = 0;
    let mut window_count = 0;
    for f in families {
        for relation in f["bindings"]
            .as_array()
            .ok_or_else(|| bad("family relation list missing"))?
        {
            let host = relation["host_instance"]
                .as_str()
                .ok_or_else(|| bad("host relation key"))?;
            let window = relation["window_instance"]
                .as_str()
                .ok_or_else(|| bad("window relation key"))?;
            let wall = bounds(&relation["wall_bounds_mm"])?;
            let rough = bounds(&relation["rough_opening_mm"])?;
            let hs = actual
                .iter()
                .filter(|((i, _), _)| i == host)
                .map(|(_, b)| *b)
                .collect::<Vec<_>>();
            let ws = actual
                .iter()
                .filter(|((i, _), _)| i == window)
                .map(|(_, b)| *b)
                .collect::<Vec<_>>();
            if hs.len() != 4
                || ws.len() != 5
                || !inside(rough, wall)
                || hs.iter().any(|b| !inside(*b, wall) || overlap(*b, rough))
                || ws.iter().any(|b| !inside(*b, rough))
            {
                return Err(bad(
                    "native hosted fixed-window material or aperture differs",
                ));
            }
            let want = volume(wall) - volume(rough);
            let got: f64 = hs.iter().map(|b| volume(*b)).sum();
            if (want - got).abs() > 1e-9 * (1. + want.abs()) {
                return Err(bad(
                    "native host wall material does not fill the complement of aperture",
                ));
            }
            let host_prototype = f["host_prototype"]
                .as_str()
                .ok_or_else(|| bad("host prototype missing"))?;
            let window_prototype = f["window_prototype"]
                .as_str()
                .ok_or_else(|| bad("window prototype missing"))?;
            let host_id = native_family_instance(graph, host, host_prototype, actual)?;
            let window_id = native_family_instance(graph, window, window_prototype, actual)?;
            if host_id["definition_uuid"] == window_id["definition_uuid"] {
                return Err(bad("window and host must have separate native definitions"));
            }
            native_relations.push(json!({"family_id":FAMILY_ID,"occurrence_key":relation["occurrence_key"],"host":host_id,"window":window_id,"rough_opening_mm":relation["rough_opening_mm"]}));
            host_count += hs.len();
            window_count += ws.len();
            checked += 1;
        }
    }
    if checked == 0 {
        return Err(bad("empty native family proof"));
    }
    Ok(
        json!({"schema":"tomoai.fixed-window-family-native-proof/1","state":"cold_hosted_window_assembly_verified",
        "verified_host_window_pairs":checked,"host_native_closed_members":host_count,"window_native_closed_members":window_count,"native_relations":native_relations,
        "host_representation":"four_disjoint_native_wall_members","single_wall_boolean_cut":false,
        "native_bounds_tolerance_m":1e-9,"raw_exact_contact_verified":false,"exact_native_occurrence_composition_verified":false,"native_3dm_reference_verified":false,
        "native_blueprint_binding_persisted":false,"live_associative_resize_supported":false,
        "project_write_authorized":false,"structural_verified":false}),
    )
}

/// Explicit local operator path: no fabricated agent receipt. Take only a
/// raw typed family-bearing component-layout request, not a native plan.
pub fn run_local(raw: &[u8], native: &Path, pin: &str, out: &Path) -> Result<Value> {
    let v = crate::request::strict_json_bounded(raw, crate::component_layout::MAX_INPUT)
        .map_err(|_| bad("strict family request JSON required"))?;
    let plan = if v["schema"] == "tomoai.family-layout/1" {
        prepare_family_layout(raw)?
    } else {
        crate::component_layout::prepare_component_layout(raw)?
    };
    if plan.get("fixed_window_families").is_none() {
        return Err(bad("hosted_window_families required"));
    }
    crate::reference_runner::run_agent_draft(
        &plan,
        &json!({
            "planning_origin":"local_explicit_window_family_request","source_evidence":null,
            "model_calls":0,"request_sha256":crate::agent_loop::hash(raw),"project_write_authorized":false
        }),
        native,
        pin,
        out,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request() -> Value {
        json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"window-test","evidence":{"kind":"explicit_concept"},
         "materials":[{"key":"wall","rgb":[180,180,170]},{"key":"frame","rgb":[75,75,75]},{"key":"glass","rgb":[140,180,200]}],
         "prototypes":[],"instances":[],"hosted_window_families":[{"family_id":FAMILY_ID,"key":"fixed","wall_size_mm":[3000,240,3000],
          "opening_x_mm":900,"sill_mm":900,"width_mm":1200,"height_mm":1200,"frame_width_mm":50,"frame_depth_mm":100,"glass_depth_mm":20,
          "wall_material":"wall","frame_material":"frame","glass_material":"glass",
          "occurrences":[{"key":"first","group":"floor-one","origin_mm":[0,0,0]},{"key":"second","group":"floor-one","origin_mm":[3500,0,0]}]}]})
    }
    fn prepare(v: &Value) -> Result<Value> {
        crate::component_layout::prepare_component_layout(&serde_json::to_vec(v).unwrap())
    }
    #[test]
    fn reusable_family_expands_to_real_component_layout_shapes_and_apertures() {
        let r = request();
        let p = prepare(&r).unwrap();
        assert_eq!(p["assembly_plan"]["component_count"], 9);
        assert_eq!(p["world_components"].as_array().unwrap().len(), 18);
        assert_eq!(p["world_protected_voids"].as_array().unwrap().len(), 8);
        assert_eq!(
            p["document_manifest_template"]["prototypes"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        let family = &p["fixed_window_families"]["families"][0];
        assert_eq!(family["parameter_recipe"], r["hosted_window_families"][0]);
        assert_eq!(family["bindings"].as_array().unwrap().len(), 2);
        assert_eq!(
            family["bindings"][0]["rough_opening_mm"],
            json!({"origin_mm":[900,0,900],"size_mm":[1200,240,1200]})
        );
        assert_eq!(family["single_wall_boolean_cut"], false);
        assert_eq!(p["execution_authorized"], false);
        assert_eq!(prepare(&r).unwrap(), p);
    }
    #[test]
    fn rejects_bad_opening_or_type_without_silent_rounding() {
        for (key, value) in [
            ("sill_mm", json!(0)),
            ("opening_x_mm", json!(1800)),
            ("frame_width_mm", json!(600)),
            ("frame_depth_mm", json!(101)),
            ("glass_depth_mm", json!(110)),
            ("family_id", json!("unknown/1")),
            ("glass_material", json!("missing")),
        ] {
            let mut r = request();
            r["hosted_window_families"][0][key] = value;
            assert!(prepare(&r).is_err(), "{key}");
        }
        let mut r = request();
        r["hosted_window_families"][0]["occurrences"][1]["origin_mm"] = json!([0, 0, 0]);
        assert!(prepare(&r).is_err());
    }
}
