//! Review a bounded building plan against the existing analytic layout compiler.
//! No geometry, file, model, research, or project execution in this layer.
use crate::{
    component_layout_analytic::prepare_analytic_component_layout,
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
pub const MAX_INPUT: usize = 512 * 1024;
type BoxMm = [[i64; 3]; 2];

fn bad(s: &'static str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn key(s: &str) -> bool {
    (1..=16).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn object(v: &Value) -> bool {
    v.is_object()
}
fn str0(v: &Value) -> Result<&str> {
    v.as_str()
        .ok_or_else(|| bad("compiled layout identity missing"))
}
fn rows(v: &Value) -> Result<&[Value]> {
    v.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| bad("compiled layout rows missing"))
}
fn xyz(v: &Value) -> Result<[i64; 3]> {
    let q = rows(v)?;
    if q.len() != 3 {
        return Err(bad("compiled integer XYZ required"));
    }
    Ok([
        q[0].as_i64().ok_or_else(|| bad("compiled integer XYZ"))?,
        q[1].as_i64().ok_or_else(|| bad("compiled integer XYZ"))?,
        q[2].as_i64().ok_or_else(|| bad("compiled integer XYZ"))?,
    ])
}
fn bounds(v: &Value) -> Result<BoxMm> {
    Ok([
        xyz(&v["bounds_mm"]["min_mm"])?,
        xyz(&v["bounds_mm"]["max_mm"])?,
    ])
}
fn idx<'a>(v: &'a Value, k: &str) -> Result<BTreeMap<&'a str, &'a Value>> {
    let mut out = BTreeMap::new();
    for row in rows(v)? {
        if out.insert(str0(&row[k])?, row).is_some() {
            return Err(bad("duplicate compiled identity"));
        }
    }
    Ok(out)
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Basis {
    ExplicitConceptAssumption,
    ReferenceImageEstimate,
}
impl Basis {
    fn wire(self) -> &'static str {
        match self {
            Self::ExplicitConceptAssumption => "explicit_concept_assumption",
            Self::ReferenceImageEstimate => "reference_image_estimate",
        }
    }
    fn admitted(self, photo: bool) -> bool {
        photo || matches!(self, Self::ExplicitConceptAssumption)
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Datum {
    z_mm: i64,
    basis: Basis,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Level {
    group: String,
    span_from_datum_mm: [i64; 2],
    basis: Basis,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FrameParts {
    low_jamb: String,
    high_jamb: String,
    sill: String,
    head: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Facade {
    instance: String,
    prototype: String,
    frame_material: String,
    void_index: usize,
    parts: FrameParts,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Roof {
    NotInScope,
    UnsupportedFreeformUnbuilt,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    datum: Datum,
    levels: Vec<Level>,
    front: Facade,
    end: Facade,
    roof: Roof,
    layout: Value,
}

struct Compiled<'a> {
    world: BTreeMap<(&'a str, &'a str), &'a Value>,
    members: BTreeMap<&'a str, &'a Value>,
    materials: BTreeMap<&'a str, &'a Value>,
    bindings: BTreeMap<&'a str, &'a Value>,
    bodies: BTreeMap<&'a str, &'a Value>,
    provenance: BTreeMap<&'a str, &'a Value>,
    voids: BTreeMap<(&'a str, u64), &'a Value>,
}
fn open_facade(
    f: &Facade,
    u: usize,
    c: &Compiled<'_>,
    exterior: BoxMm,
) -> Result<(Vec<i64>, Value)> {
    if ![&f.instance, &f.prototype, &f.frame_material]
        .into_iter()
        .all(|s| key(s))
    {
        return Err(bad("invalid facade keys"));
    }
    let v = 1 - u;
    let proto = *c
        .members
        .get(f.prototype.as_str())
        .ok_or_else(|| bad("facade prototype absent"))?;
    if !rows(&proto["instances"])?
        .iter()
        .any(|i| i["key"] == f.instance.as_str())
    {
        return Err(bad("facade is not an occurrence of the declared prototype"));
    }
    let material = *c
        .materials
        .get(f.frame_material.as_str())
        .ok_or_else(|| bad("facade palette material absent"))?;
    let gap = *c
        .voids
        .get(&(f.instance.as_str(), f.void_index as u64))
        .ok_or_else(|| bad("facade must reference a compiled protected void"))?;
    if gap["shape"]["kind"] != "rect_prism" {
        return Err(bad(
            "first facade profile requires rectangular protected openings",
        ));
    }
    let g = bounds(gap)?;
    // Narrow world convention: front is the minimum-Y side; end is
    // the maximum-X side. Reject interior frames relabeled as facades.
    let side = if u == 0 { 0 } else { 1 };
    if g[side][v] != exterior[side][v] {
        return Err(bad(
            "facade opening is not on its compiled exterior support plane",
        ));
    }

    let mut frame = Vec::new();
    let mut seen = BTreeSet::new();
    let mut ids = Vec::new();
    for part in [
        &f.parts.low_jamb,
        &f.parts.high_jamb,
        &f.parts.sill,
        &f.parts.head,
    ] {
        if !key(part) || !seen.insert(part) {
            return Err(bad("four distinct authored facade parts required"));
        }
        // Narrow profile: each frame member is the sole expansion of its part.
        let prefix = format!("p{}-{}-{}-", f.prototype.len(), f.prototype, part);
        let id = format!("{prefix}000-000-000");
        if !rows(&proto["members"])?.iter().any(|p| p == id.as_str())
            || c.bodies
                .get(id.as_str())
                .is_none_or(|b| b["shape"]["kind"] != "rect_prism")
            || c.provenance
                .get(id.as_str())
                .is_none_or(|p| p["role"] != "facade_frame")
            || c.bindings
                .get(id.as_str())
                .is_none_or(|p| p["material"] != f.frame_material.as_str())
        {
            return Err(bad(
                "facade part source key, native body role/shape or material disagrees",
            ));
        }
        // An explicit repeated expansion of this same part may not masquerade as a single frame member.
        if c.bodies
            .contains_key(format!("{prefix}001-000-000").as_str())
        {
            return Err(bad(
                "repeated frame member needs a separate certified profile",
            ));
        }
        let w = *c
            .world
            .get(&(f.instance.as_str(), id.as_str()))
            .ok_or_else(|| bad("facade body not placed on declared occurrence"))?;
        let a = bounds(w)?;
        if [a[0][v], a[1][v]] != [g[0][v], g[1][v]] {
            return Err(bad("frame depth does not exactly bound protected opening"));
        }
        frame.push(a);
        ids.push(id);
    }
    let (l, r, s, h) = (frame[0], frame[1], frame[2], frame[3]);
    if l[1][u] != g[0][u]
        || r[0][u] != g[1][u]
        || [l[0][2], l[1][2]] != [g[0][2], g[1][2]]
        || [r[0][2], r[1][2]] != [g[0][2], g[1][2]]
        || s[1][2] != g[0][2]
        || h[0][2] != g[1][2]
        || [s[0][u], s[1][u]] != [g[0][u], g[1][u]]
        || [h[0][u], h[1][u]] != [g[0][u], g[1][u]]
    {
        return Err(bad("actual four facade parts do not bound that opening"));
    }
    // Ignore world translation, horizontal mirroring, side name and materials.
    let mut jamb = [l[1][u] - l[0][u], r[1][u] - r[0][u]];
    jamb.sort();
    let sig = vec![
        g[1][u] - g[0][u],
        g[1][2] - g[0][2],
        g[1][v] - g[0][v],
        jamb[0],
        jamb[1],
        s[1][2] - s[0][2],
        h[1][2] - h[0][2],
    ];
    Ok((
        sig,
        json!({"instance":f.instance,"prototype":f.prototype,"frame_material":f.frame_material,
        "frame_rgb":material["rgb"],"frame_bodies":ids,"void_index":f.void_index,
        "verified_plan_opening_bounds_mm":gap["bounds_mm"],"horizontal_axis":if u==0{"x"}else{"y"},"exterior_plane":if u==0{"min_y"}else{"max_x"}}),
    ))
}

pub fn prepare(input: &[u8]) -> Result<Value> {
    let v = strict_json_bounded(input, MAX_INPUT)
        .map_err(|_| bad("strict reference building JSON required"))?;
    if !v.is_object()
        || !["datum", "front", "end", "layout"]
            .iter()
            .all(|k| object(&v[k]))
        || !["front", "end"].iter().all(|k| object(&v[k]["parts"]))
        || !rows(&v["levels"])?.iter().all(object)
    {
        return Err(bad("named reference building records required"));
    }
    let r: Request =
        serde_json::from_value(v).map_err(|_| bad("invalid reference building fields"))?;
    if r.schema != "tomoai.reference-building-plan/1"
        || r.layout["schema"] != "tomoai.component-layout/2"
        || !(1..=16).contains(&r.levels.len())
        || r.datum.z_mm.unsigned_abs() > 1_000_000
    {
        return Err(bad("reference building schema, datum or level budget"));
    }
    let plan = prepare_analytic_component_layout(
        &serde_json::to_vec(&r.layout).map_err(|_| bad("layout encoding"))?,
    )?;
    let photo = plan["evidence"]["state"] == "declared_only";
    if !r.datum.basis.admitted(photo) {
        return Err(bad("datum has no declared photo basis"));
    }
    if r.front.instance == r.end.instance || r.front.prototype == r.end.prototype {
        return Err(bad(
            "front and end require distinct native instances and prototypes",
        ));
    }
    let m = &plan["document_manifest_template"];
    let groups = idx(&m["groups"], "key")?;
    let mut levels = BTreeMap::new();
    let mut level_receipts = Vec::new();
    for l in &r.levels {
        let [a, b] = l.span_from_datum_mm;
        if !key(&l.group)
            || !l.basis.admitted(photo)
            || a >= b
            || a.unsigned_abs() > 1_000_000
            || b.unsigned_abs() > 1_000_000
        {
            return Err(bad("invalid level group, relative Z or basis"));
        }
        let span = [r.datum.z_mm + a, r.datum.z_mm + b];
        if levels.insert(l.group.as_str(), span).is_some() || !groups.contains_key(l.group.as_str())
        {
            return Err(bad("level groups must bind compiled native groups once"));
        }
        level_receipts.push(json!({"group":l.group,"span_mm":span,"basis":l.basis.wire()}));
    }
    if levels.len() != groups.len() {
        return Err(bad("every native group needs one bounded level or zone"));
    }
    let mut world = BTreeMap::new();
    let mut exterior = [[i64::MAX; 3], [i64::MIN; 3]];
    let mut group_for_instance = BTreeMap::new();
    let mut live_groups = BTreeMap::<&str, BTreeSet<&str>>::new();
    for w in rows(&plan["world_components"])? {
        let instance = str0(&w["instance"])?;
        let group = str0(&w["group"])?;
        let z = levels
            .get(group)
            .ok_or_else(|| bad("world part has no declared level"))?;
        let [a, b] = bounds(w)?;
        if a[2] < z[0]
            || b[2] > z[1]
            || world
                .insert((instance, str0(&w["definition_body"])?), w)
                .is_some()
        {
            return Err(bad(
                "duplicate world body or actual Z outside declared group",
            ));
        }
        for i in 0..3 {
            exterior[0][i] = exterior[0][i].min(a[i]);
            exterior[1][i] = exterior[1][i].max(b[i]);
        }
        if group_for_instance
            .insert(instance, group)
            .is_some_and(|prior| prior != group)
        {
            return Err(bad("world instance belongs to inconsistent groups"));
        }
        live_groups.entry(group).or_default().insert(instance);
    }
    for (group, rec) in groups {
        let ids = rows(&rec["members"])?
            .iter()
            .map(str0)
            .collect::<Result<BTreeSet<_>>>()?;
        if live_groups.get(group) != Some(&ids) {
            return Err(bad("native instance/group membership disagrees"));
        }
    }
    let bodies = idx(&plan["native_bodies"], "id")?;
    let provenance = idx(&plan["body_provenance"], "body")?;
    if provenance.values().any(|p| p["role"] == "roof") {
        return Err(bad("roof is deliberately unbuilt in this plan profile"));
    }
    let mut voids = BTreeMap::new();
    for w in rows(&plan["world_protected_voids"])? {
        let k = (
            str0(&w["instance"])?,
            w["void_index"]
                .as_u64()
                .ok_or_else(|| bad("compiled protected void index missing"))?,
        );
        let group = *group_for_instance
            .get(k.0)
            .ok_or_else(|| bad("protected void has no placed occurrence"))?;
        let z = levels[group];
        let [a, b] = bounds(w)?;
        if a[2] < z[0] || b[2] > z[1] || voids.insert(k, w).is_some() {
            return Err(bad(
                "duplicate protected void or world Z outside declared group",
            ));
        }
    }
    let c = Compiled {
        world,
        members: idx(&m["prototypes"], "key")?,
        materials: idx(&m["materials"], "key")?,
        bindings: idx(&m["bindings"], "body")?,
        bodies,
        provenance,
        voids,
    };
    let (front_sig, front) = open_facade(&r.front, 0, &c, exterior)?;
    let (end_sig, end) = open_facade(&r.end, 1, &c, exterior)?;
    if front_sig == end_sig {
        return Err(bad(
            "front/end geometry must differ beyond translation, mirror or palette",
        ));
    }
    // Review only shapes the current exact native carrier can actually author.
    // Unrepresentable factors are rejected, never rounded to its grid.
    crate::analytic_native_runner::preflight_analytic_plan(&plan)?;
    let roof = match r.roof {
        Roof::NotInScope => "not_in_scope",
        Roof::UnsupportedFreeformUnbuilt => "unsupported_freeform_unbuilt",
    };
    Ok(
        json!({"schema":"tomoai.reference-building-review/1","datum":{"z_mm":r.datum.z_mm,"basis":r.datum.basis.wire()},
        "levels":level_receipts,"front":front,"end":end,"roof_boundary":roof,
        "native_layout_plan":plan,"actual_geometry_generated":false,"project_write_authorized":false,
        "source_identity_verified":false,"survey_verified":false}),
    )
}

pub fn schema() -> Value {
    let obj = |properties: Value, required: Value| json!({"type":"object","properties":properties,"required":required,"additionalProperties":false});
    let key = json!({"type":"string","pattern":"^[a-z0-9-]{1,16}$"});
    let axis = z_schema();
    let basis = json!({"enum":["explicit_concept_assumption","reference_image_estimate"]});
    let parts = obj(
        json!({"low_jamb":key,"high_jamb":key,"sill":key,"head":key}),
        json!(["low_jamb", "high_jamb", "sill", "head"]),
    );
    let facet = obj(
        json!({"instance":key,"prototype":key,"frame_material":key,"void_index":{"type":"integer","minimum":0,"maximum":31},"parts":parts}),
        json!([
            "instance",
            "prototype",
            "frame_material",
            "void_index",
            "parts"
        ]),
    );
    let level = obj(
        json!({"group":key,"span_from_datum_mm":{"type":"array","minItems":2,"maxItems":2,"items":axis},"basis":basis}),
        json!(["group", "span_from_datum_mm", "basis"]),
    );
    obj(
        json!({"schema":{"const":"tomoai.reference-building-plan/1"},
        "datum":obj(json!({"z_mm":axis,"basis":basis}),json!(["z_mm","basis"])),
        "levels":{"type":"array","minItems":1,"maxItems":16,"items":level},
        "front":facet,"end":facet,"roof":{"enum":["not_in_scope","unsupported_freeform_unbuilt"]},
        "layout":crate::component_layout_analytic::analytic_layout_schema()}),
        json!(["schema", "datum", "levels", "front", "end", "roof", "layout"]),
    )
}
fn z_schema() -> Value {
    json!({"type":"integer","minimum":-1000000,"maximum":1000000})
}

#[cfg(test)]
mod tests {
    use super::*;
    fn proto(name: &str, u: usize, w: i64, h: i64, d: i64, material: &str) -> Value {
        let perm = |p: [i64; 3]| if u == 0 { p } else { [p[1], p[0], p[2]] };
        let shape = |p: [i64; 3], s: [i64; 3]| json!({"kind":"rect_prism","origin_mm":perm(p),"size_mm":perm(s)});
        let part = |key: &str, p: [i64; 3], s: [i64; 3]| {
            json!({"key":key,"role":"facade_frame","material":material,
            "basis":"explicit_concept_assumption","photo_region_note":"authored geometric control, not a measurement","shape":shape(p,s),"repeats":[]})
        };
        json!({"key":name,"extent_mm":perm([w+250,d,h+250]),"parts":[
            part("low",[0,0,125],[125,d,h]),part("high",[w+125,0,125],[125,d,h]),
            part("sill",[125,0,0],[w,d,125]),part("head",[125,0,h+125],[w,d,125])],
            "protected_voids":[shape([125,0,125],[w,d,h])]})
    }
    fn fixture() -> Value {
        let facet = |n: &str, m: &str| {
            json!({"instance":format!("{n}-a"),"prototype":n,"frame_material":m,"void_index":0,
            "parts":{"low_jamb":"low","high_jamb":"high","sill":"sill","head":"head"}})
        };
        json!({"schema":"tomoai.reference-building-plan/1","datum":{"z_mm":1000,"basis":"explicit_concept_assumption"},
            "levels":[{"group":"ground","span_from_datum_mm":[0,1750],"basis":"explicit_concept_assumption"},{"group":"upper","span_from_datum_mm":[2000,3750],"basis":"explicit_concept_assumption"}],
            "front":facet("front","blue"),"end":facet("end","red"),"roof":"unsupported_freeform_unbuilt",
            "layout":{"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm",
              "building_key":"generic-ctrl","evidence":{"kind":"explicit_concept"},
              "materials":[{"key":"blue","rgb":[12,48,196]},{"key":"red","rgb":[192,32,13]}],
              "prototypes":[proto("front",0,1000,1250,125,"blue"),proto("end",1,750,1000,250,"red")],
              "instances":[{"key":"front-a","prototype":"front","group":"ground","origin_mm":[0,0,1000]},
                 {"key":"front-b","prototype":"front","group":"ground","origin_mm":[1500,0,1000]},
                 {"key":"end-a","prototype":"end","group":"ground","origin_mm":[3000,0,1000]},{"key":"front-upper","prototype":"front","group":"upper","origin_mm":[0,0,3000]}]}})
    }
    fn review(v: &Value) -> Result<Value> {
        prepare(&serde_json::to_vec(v).unwrap())
    }
    #[test]
    fn actual_compiler_two_independent_facades_has_native_definitions_and_real_voids() {
        let v = fixture();
        let q = review(&v).unwrap();
        let p = &q["native_layout_plan"];
        assert_eq!(
            p,
            &prepare_analytic_component_layout(&serde_json::to_vec(&v["layout"]).unwrap()).unwrap()
        );
        assert_eq!(p["native_bodies"].as_array().unwrap().len(), 8);
        assert_eq!(p["world_components"].as_array().unwrap().len(), 16);
        assert_eq!(p["world_protected_voids"].as_array().unwrap().len(), 4);
        assert_eq!(
            q["front"]["verified_plan_opening_bounds_mm"],
            json!({"min_mm":[125,0,1125],"max_mm":[1125,125,2375]})
        );
        assert_eq!(
            q["end"]["verified_plan_opening_bounds_mm"],
            json!({"min_mm":[3000,125,1125],"max_mm":[3250,875,2125]})
        );
        assert_eq!(q["roof_boundary"], "unsupported_freeform_unbuilt");
        assert_eq!(q["project_write_authorized"], false);
        assert_eq!(q["actual_geometry_generated"], false);
        assert_eq!(
            p["document_manifest_template"]["groups"][0]["members"],
            json!(["end-a", "front-a", "front-b"])
        );
    }
    #[test]
    #[ignore = "requires explicitly pinned real local TOMO3D CLI"]
    fn actual_two_level_native_block_group_material_and_voids() {
        let native = std::path::PathBuf::from(
            std::env::var_os("TOMOAI_BUILDING_NATIVE").expect("native CLI path"),
        );
        let pin = std::env::var("TOMOAI_BUILDING_NATIVE_SHA").expect("native CLI independent SHA");
        let parent = std::path::PathBuf::from(
            std::env::var_os("TOMOAI_BUILDING_RUN_ROOT").expect("fresh isolated root"),
        );
        let review = review(&fixture()).unwrap();
        let actual = crate::reference_runner::run_agent_draft(
            &review["native_layout_plan"],
            &json!({"state":"independent_explicit_concept_building_test"}),
            &native,
            &pin,
            &parent,
        )
        .unwrap();
        assert_eq!(actual["state"], "isolated_native_document_verified");
        assert_eq!(actual["actual_occurrence_bounds_checked"], 16);
        assert_eq!(actual["protected_voids_checked"], 4);
        assert_eq!(actual["project_write_authorized"], false);
        assert_eq!(actual["live_desktop_verified"], false);
        println!(
            "actual native building review: {} world bodies; {} protected voids",
            actual["actual_occurrence_bounds_checked"], actual["protected_voids_checked"]
        );
    }
    #[test]
    fn fake_text_assignments_wrong_palette_same_facade_and_unknown_datum_refuse() {
        for (p, value) in [
            ("/front/parts/low_jamb", json!("made-up")),
            ("/front/frame_material", json!("red")),
            ("/front/void_index", json!(1)),
            ("/levels/0/span_from_datum_mm/1", json!(600)),
            ("/datum/basis", json!("reference_image_estimate")),
            ("/roof", json!("already_built")),
        ] {
            let mut v = fixture();
            *v.pointer_mut(p).unwrap() = value;
            assert!(review(&v).is_err(), "{p}");
        }
        let mut v = fixture();
        v["layout"]["prototypes"][1] = proto("end", 1, 1000, 1250, 125, "red");
        assert!(review(&v)
            .unwrap_err()
            .message
            .contains("beyond translation, mirror or palette"));
        let mut v = fixture();
        v["layout"]["instances"][1]["origin_mm"][1] = json!(-375);
        assert!(review(&v)
            .unwrap_err()
            .message
            .contains("not on its compiled exterior support plane"));
        let mut off_grid = fixture();
        off_grid["layout"]["instances"][1]["origin_mm"][0] = json!(1501);
        assert!(review(&off_grid).unwrap_err().message.contains("grid"));
        let mut v = fixture();
        v["layout"]["prototypes"][0]["parts"][0]["role"] = json!("roof");
        assert!(review(&v)
            .unwrap_err()
            .message
            .contains("roof is deliberately unbuilt"));
    }
}
