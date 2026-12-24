//! Bounded orthogonal parametric assembly; no execution or survey claims.
use crate::{
    component_layout::{prepare_component_layout_at_datums, LayoutDatums},
    parametric_wall_blueprint,
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
pub const MAX_INPUT: usize = 128 * 1024;
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Variant {
    opening_x_mm: i64,
    opening_width_mm: i64,
    opening_sill_mm: i64,
    opening_height_mm: i64,
    rgb: [u8; 3],
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Recipe {
    schema: String,
    building_key: String,
    basis: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    joint_policy: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    slab_policy: Option<String>,
    unit_centerline_mm: [i64; 2],
    wall_thickness_mm: i64,
    max_wall_thickness_mm: i64,
    wall_height_mm: i64,
    slab_mm: i64,
    roof_mm: i64,
    unit_stations_mm: Vec<i64>,
    floors: Vec<Vec<usize>>,
    variants: Vec<Variant>,
    frame_stations_mm: Vec<i64>,
    frame_height_mm: i64,
    post_mm: i64,
    beam_height_mm: i64,
    deck_mm: i64,
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn dim(a: i64) -> bool {
    (1..=100_000).contains(&a)
}
fn rect(o: [i64; 3], s: [i64; 3]) -> Value {
    json!({"origin_mm":o,"size_mm":s})
}
fn part(k: &str, role: &str, material: &str, o: [i64; 3], s: [i64; 3]) -> Value {
    json!({"key":k,"role":role,"rect":rect(o,s),"repeats":[],"material":material,"basis":"explicit_concept_assumption","photo_region_note":"Explicit parametric concept, not surveyed or structural evidence"})
}
fn proto(k: &str, lo: [i64; 3], extent: [i64; 3], parts: Vec<Value>, voids: Vec<Value>) -> Value {
    json!({"key":k,"local_min_mm":lo,"extent_mm":extent,"parts":parts,"protected_voids":voids})
}
fn placed(k: String, p: &str, g: &str, o: [i64; 3]) -> Value {
    json!({"key":k,"prototype":p,"group":g,"origin_mm":o})
}
fn named(v: &Value, k: &str) -> bool {
    v[k].as_array()
        .is_some_and(|a| a.iter().all(Value::is_object))
}
pub fn prepare(bytes: &[u8]) -> Result<Value> {
    prepare_at_datums(bytes, None)
}
fn prepare_at_datums(bytes: &[u8], datums: Option<&LayoutDatums>) -> Result<Value> {
    let v = strict_json_bounded(bytes, MAX_INPUT)
        .map_err(|_| bad("strict building recipe JSON required"))?;
    if !v.is_object() || !named(&v, "variants") {
        return Err(bad("named recipe required"));
    }
    if v.get("joint_policy").is_some_and(Value::is_null)
        || v.get("slab_policy").is_some_and(Value::is_null)
    {
        return Err(bad("explicit policy may not be null"));
    }
    let r: Recipe = serde_json::from_value(v).map_err(|_| bad("invalid building recipe"))?;
    let connected=match (r.schema.as_str(),r.joint_policy.as_deref(),r.slab_policy.as_deref()) {
        ("tomoai.parametric-building/1",None,None)=>false,
        ("tomoai.parametric-building/2",Some("shared_party_wall"),Some("single_per_floor"))=>true,
        _=>return Err(bad("new continuous buildings require explicit shared_party_wall and single_per_floor; legacy /1 is a detached-axis recipe")),
    };
    let [w, d] = r.unit_centerline_mm;
    let t = r.wall_thickness_mm;
    let mt = r.max_wall_thickness_mm;
    let h = r.wall_height_mm;
    let s = r.slab_mm;
    let p = r.post_mm;
    let bh = r.beam_height_mm;
    let fh = r.frame_height_mm;
    let deck = r.deck_mm;
    if r.basis != "explicit_concept_assumption"
        || ![w, d, t, mt, h, s, r.roof_mm, p, bh, fh, deck]
            .into_iter()
            .all(dim)
        || t % 2 != 0
        || mt % 2 != 0
        || p % 2 != 0
        || !(22..=1000).contains(&mt)
        || !(20..=mt).contains(&t)
        || !(100..=20000).contains(&h)
        || w <= mt
        || d <= mt
        || fh <= bh
        || !(2..=if connected { 7 } else { 8 }).contains(&r.unit_stations_mm.len())
        || !(2..=8).contains(&r.frame_stations_mm.len())
        || !(1..=6).contains(&r.floors.len())
        || !(1..=4).contains(&r.variants.len())
    {
        return Err(bad("building dimension or count outside supported scope"));
    }
    let a = mt / 2;
    let b = t / 2;
    let q = p / 2;
    let floor_h = s + h;
    let xs = &r.unit_stations_mm;
    let fs = &r.frame_stations_mm;
    if xs[0] != 0
        || xs.iter().chain(fs).any(|&x| !(0..=1_000_000).contains(&x))
        || xs
            .windows(2)
            .any(|x| x[1] - x[0] != if connected { w } else { w + mt })
        || fs.windows(2).any(|x| x[1] - x[0] < p)
    {
        return Err(bad(
            "station order or portal spacing; shared-party-wall axes use the unit centerline width, legacy detached axes use width plus max thickness",
        ));
    }
    let width = xs[xs.len() - 1] + w + mt;
    let dep = d + mt;
    if fs.iter().any(|&x| x - q < -a || x + q > width - a) || p * 2 >= dep {
        return Err(bad("portal frame outside artificial ground"));
    }
    let used = r.floors.iter().flatten().copied().collect::<BTreeSet<_>>();
    if r.floors
        .iter()
        .any(|f| f.len() != xs.len() || f.iter().any(|&i| i >= r.variants.len()))
        || used.len() != r.variants.len()
    {
        return Err(bad("floor station or unused variant"));
    }
    let mut mats = vec![json!({"key":"struct","rgb":[190,190,190]})];
    let mut protos = Vec::new();
    let mut ins = Vec::new();
    for (i, var) in r.variants.iter().enumerate() {
        let x = var.opening_x_mm;
        let ow = var.opening_width_mm;
        let oh = var.opening_height_mm;
        let sill = var.opening_sill_mm;
        if ![x, ow, oh].into_iter().all(dim)
            || !(0..=100_000).contains(&sill)
            || x <= a
            || x + ow >= w - a
            || sill + oh >= h
        {
            return Err(bad("facade opening intersects corner or roof"));
        }
        let k = format!("unit-{i}");
        let c = format!("color-{i}");
        mats.push(json!({"key":c,"rgb":var.rgb}));
        let mut parts = vec![
            part("slab", "floor", "struct", [-a, -a, 0], [w + mt, dep, s]),
            part("left", "wall", "struct", [-b, -a, s], [t, dep, h]),
            part("right", "wall", "struct", [w - b, -a, s], [t, dep, h]),
            part("rear", "wall", "struct", [b, d - b, s], [w - t, t, h]),
            part("front-l", "wall", &c, [b, -b, s], [x - b, t, h]),
            part(
                "front-r",
                "wall",
                &c,
                [x + ow, -b, s],
                [w - b - x - ow, t, h],
            ),
            part(
                "header",
                "wall",
                &c,
                [x, -b, s + sill + oh],
                [ow, t, h - sill - oh],
            ),
        ];
        if sill > 0 {
            parts.push(part("sill", "wall", &c, [x, -b, s], [ow, t, sill]));
        }
        if connected {
            parts.retain(|p| !matches!(p["key"].as_str(), Some("slab" | "left" | "right")));
        }
        protos.push(proto(
            &k,
            [-a, -a, 0],
            [w + mt, dep, floor_h],
            parts,
            vec![
                rect([x, -a, s + sill], [ow, mt, oh]),
                rect([b, b, s], [w - t, d - t, h]),
            ],
        ));
    }
    if connected {
        // One shared wall per centerline. Units own only their front/rear wall
        // bands and apertures; the adjacent units butt onto opposite faces of
        // the same partition, preserving the fixed axis when thickness changes.
        protos.push(proto(
            "party-wall",
            [-a, -a, 0],
            [mt, dep, floor_h],
            vec![part("wall", "wall", "struct", [-b, -a, s], [t, dep, h])],
            vec![],
        ));
        protos.push(proto(
            "floor-slab",
            [-a, -a, 0],
            [width, dep, s],
            vec![part(
                "slab",
                "floor",
                "struct",
                [-a, -a, 0],
                [width, dep, s],
            )],
            vec![],
        ));
    }
    protos.push(proto(
        "portal",
        [-q, -a, 0],
        [p, dep, fh],
        vec![
            part("post-a", "pilotis", "struct", [-q, -a, 0], [p, p, fh - bh]),
            part(
                "post-b",
                "pilotis",
                "struct",
                [-q, d + a - p, 0],
                [p, p, fh - bh],
            ),
            part("beam", "other", "struct", [-q, -a, fh - bh], [p, dep, bh]),
        ],
        vec![],
    ));
    protos.push(proto(
        "deck",
        [-a, -a, 0],
        [width, dep, deck],
        vec![part(
            "deck",
            "floor",
            "struct",
            [-a, -a, 0],
            [width, dep, deck],
        )],
        vec![],
    ));
    for (i, &x) in fs.iter().enumerate() {
        ins.push(placed(format!("frame-{i}"), "portal", "ground", [x, 0, 0]));
    }
    ins.push(placed("deck-instance".into(), "deck", "ground", [0, 0, fh]));
    for (j, f) in r.floors.iter().enumerate() {
        let g = format!("floor-{j}");
        if connected {
            let z = fh + deck + j as i64 * floor_h;
            ins.push(placed(format!("slab-{j}"), "floor-slab", &g, [0, 0, z]));
            for (i, x) in xs
                .iter()
                .copied()
                .chain(std::iter::once(xs[xs.len() - 1] + w))
                .enumerate()
            {
                ins.push(placed(
                    format!("party-{j}-{i}"),
                    "party-wall",
                    &g,
                    [x, 0, z],
                ));
            }
        }
        for (i, &variant) in f.iter().enumerate() {
            ins.push(placed(
                format!("unit-{j}-{i}"),
                &format!("unit-{variant}"),
                &g,
                [xs[i], 0, fh + deck + j as i64 * floor_h],
            ));
        }
    }
    protos.push(proto(
        "roof",
        [-a, -a, 0],
        [width, dep, r.roof_mm],
        vec![part(
            "roof",
            "roof",
            "struct",
            [-a, -a, 0],
            [width, dep, r.roof_mm],
        )],
        vec![],
    ));
    ins.push(placed(
        "roof-instance".into(),
        "roof",
        "roof-group",
        [0, 0, fh + deck + r.floors.len() as i64 * floor_h],
    ));
    let layout = json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":r.building_key,"evidence":{"kind":"explicit_concept"},"materials":mats,"prototypes":protos,"instances":ins});
    let compiled = prepare_component_layout_at_datums(
        &serde_json::to_vec(&layout).map_err(|_| bad("cannot serialize layout"))?,
        datums,
    )?;
    // Existing Blueprint handles only fixed cardinal rails, not joined room geometry.
    let levels = (0..r.floors.len())
        .map(|i| fh + deck + i as i64 * floor_h)
        .collect::<Vec<_>>();
    let bp = json!({"schema":"tomoai.parametric-wall-blueprint/1","name":"building-side-walls","thickness_controls":[{"key":"wall","value_mm":t,"min_mm":20,"max_mm":mt}],"walls":[{"key":"left","start_mm":[0,-a],"end_mm":[0,d+a],"base_mm":s,"height_mm":h,"thickness_key":"wall","levels_mm":levels},{"key":"right","start_mm":[w,-a],"end_mm":[w,d+a],"base_mm":s,"height_mm":h,"thickness_key":"wall","levels_mm":levels}]});
    let mut bp = bp;
    if connected {
        bp["walls"]=json!(xs.iter().copied().chain(std::iter::once(xs[xs.len()-1]+w)).enumerate().map(|(i,x)|json!({"key":format!("party-{i}"),"start_mm":[x,-a],"end_mm":[x,d+a],"base_mm":s,"height_mm":h,"thickness_key":"wall","levels_mm":levels})).collect::<Vec<_>>());
    }
    let blueprint = parametric_wall_blueprint::prepare(
        &serde_json::to_vec(&bp).map_err(|_| bad("cannot serialize blueprint"))?,
    )?;
    let mut plan = json!({"schema":"tomoai.parametric-building-plan/1","recipe":r,"component_layout_request":layout,"component_layout_plan":compiled,"side_wall_blueprint":blueprint,"blueprint_scope":"first station side-wall rails only, not full building or baked IDs","parameter_recompile_requires_no_model":true,"native_associative_document_update_implemented":false,"structural_verified":false,"survey_verified":false,"execution_authorized":false,"actual_geometry_generated":false});
    if connected {
        plan["blueprint_scope"] = json!(
            "all shared and exterior side-wall axes only; native associative linkage unverified"
        );
        plan["connection_semantics"] = json!({"joint_policy":"shared_party_wall","slab_policy":"single_per_floor","intentional_gap":false,"shared_axis_count_per_floor":xs.len()+1,"centerlines_mm":xs.iter().copied().chain(std::iter::once(xs[xs.len()-1]+w)).collect::<Vec<_>>(),"structural_verified":false});
    }
    Ok(plan)
}
/// New model/MCP concept; old detached /1 may only be read/recompiled locally.
pub(crate) fn prepare_connected(bytes: &[u8]) -> Result<Value> {
    prepare_connected_at_datums(bytes, None)
}
fn prepare_connected_at_datums(bytes: &[u8], datums: Option<&LayoutDatums>) -> Result<Value> {
    let p = prepare_at_datums(bytes, datums)?;
    if p["recipe"]["schema"] != "tomoai.parametric-building/2" {
        return Err(bad("new concepts require a shared party wall policy"));
    }
    Ok(p)
}
pub fn schema() -> Value {
    fn obj(p: Value) -> Value {
        let ks = p.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        json!({"type":"object","properties":p,"required":ks,"additionalProperties":false})
    }
    fn int(lo: i64, hi: i64) -> Value {
        json!({"type":"integer","minimum":lo,"maximum":hi})
    }
    fn arr(v: Value, lo: usize, hi: usize) -> Value {
        json!({"type":"array","items":v,"minItems":lo,"maxItems":hi})
    }
    let dim = int(1, 100000);
    let variant = obj(
        json!({"opening_x_mm":dim,"opening_width_mm":dim,"opening_sill_mm":int(0,100000),"opening_height_mm":dim,"rgb":arr(int(0,255),3,3)}),
    );
    obj(
        json!({"schema":{"const":"tomoai.parametric-building/2"},"joint_policy":{"const":"shared_party_wall"},"slab_policy":{"const":"single_per_floor"},"building_key":{"type":"string","pattern":"^[a-z0-9-]{1,16}$"},"basis":{"const":"explicit_concept_assumption"},"unit_centerline_mm":arr(dim.clone(),2,2),"wall_thickness_mm":{"type":"integer","minimum":20,"maximum":1000,"multipleOf":2},"max_wall_thickness_mm":{"type":"integer","minimum":22,"maximum":1000,"multipleOf":2},"wall_height_mm":int(100,20000),"slab_mm":dim,"roof_mm":dim,"unit_stations_mm":arr(int(0,1000000),2,7),"floors":arr(arr(int(0,3),2,8),1,6),"variants":arr(variant,1,4),"frame_stations_mm":arr(int(0,1000000),2,8),"frame_height_mm":dim,"post_mm":{"type":"integer","minimum":2,"maximum":100000,"multipleOf":2},"beam_height_mm":dim,"deck_mm":dim}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wall_delta_only_changes_compiler_selected_definitions() {
        let raw = serde_json::to_vec(&input()).unwrap();
        let old = prepare(&raw).unwrap();
        assert!(prepare_connected(&raw).is_err());
        let mut legacy: Value = serde_json::from_slice(&raw).unwrap();
        legacy["joint_policy"] = Value::Null;
        assert!(run(&legacy).is_err());
        let d = prepare_wall_seed_delta(&raw, &old, 200).unwrap();
        assert_eq!(d.selected().len(), 13);
        assert_eq!(d.stage()["component_count"], 13);
        assert_eq!(
            d.stage()["batches"][0]["commands"]
                .as_array()
                .unwrap()
                .len(),
            13
        );
        assert_eq!(
            d.next()["component_layout_plan"]["document_manifest_template"],
            old["component_layout_plan"]["document_manifest_template"]
        );
        assert!(prepare_wall_seed_delta(&raw, &old, 240).is_err());
        let mut stale = old;
        stale["execution_authorized"] = json!(true);
        assert!(prepare_wall_seed_delta(&raw, &stale, 200).is_err());
    }
    #[test]
    fn connected_shared_wall_and_single_slab_close_the_joint_at_both_thicknesses() {
        let mut recipe = input();
        recipe["schema"] = json!("tomoai.parametric-building/2");
        recipe["joint_policy"] = json!("shared_party_wall");
        recipe["slab_policy"] = json!("single_per_floor");
        recipe["unit_stations_mm"] = json!([0, 4000]);
        recipe["frame_stations_mm"] = json!([125, 4000, 7750]);
        let old = run(&recipe).unwrap();
        let mut thin = recipe.clone();
        thin["wall_thickness_mm"] = json!(200);
        let new = run(&thin).unwrap();
        assert_eq!(
            old["connection_semantics"]["centerlines_mm"],
            json!([0, 4000, 8000])
        );
        assert_eq!(old["connection_semantics"], new["connection_semantics"]);
        assert_eq!(
            old["component_layout_plan"]["document_manifest_template"],
            new["component_layout_plan"]["document_manifest_template"]
        );
        for (plan, t) in [(&old, 240), (&new, 200)] {
            let rows = worlds(plan);
            assert_eq!(rows.len(), 37);
            for floor in 0..2 {
                let group = format!("floor-{floor}");
                let party = rows
                    .iter()
                    .filter(|w| {
                        w["group"] == group && w["instance"].as_str().unwrap().starts_with("party-")
                    })
                    .collect::<Vec<_>>();
                assert_eq!(party.len(), 3);
                let mid = party
                    .iter()
                    .find(|w| w["instance"] == format!("party-{floor}-1"))
                    .unwrap();
                let (lo, hi) = bounds(&mid["bounds_mm"]);
                assert_eq!((lo[0], hi[0]), (4000 - t / 2, 4000 + t / 2));
                assert_eq!(
                    rows.iter()
                        .filter(|w| w["group"] == group && w["instance"] == format!("slab-{floor}"))
                        .count(),
                    1
                );
                for unit in 0..2 {
                    let key = format!("unit-{floor}-{unit}");
                    for role in ["rear-", "front-"] {
                        let candidates = rows
                            .iter()
                            .filter(|r| {
                                r["instance"] == key
                                    && r["definition_body"].as_str().unwrap().contains(role)
                            })
                            .collect::<Vec<_>>();
                        assert!(!candidates.is_empty());
                        let butt = if unit == 0 { lo[0] } else { hi[0] };
                        assert!(candidates.iter().any(|w| {
                            let (a, b) = bounds(&w["bounds_mm"]);
                            if unit == 0 {
                                b[0] == butt
                            } else {
                                a[0] == butt
                            }
                        }));
                    }
                }
            }
        }
        let delta =
            prepare_wall_seed_delta(&serde_json::to_vec(&recipe).unwrap(), &old, 200).unwrap();
        assert_eq!(delta.selected().len(), 10);
        let mut bad = recipe.clone();
        bad["unit_stations_mm"] = json!([0, 4400]);
        assert!(run(&bad).is_err());
        let mut bad = recipe;
        bad.as_object_mut().unwrap().remove("joint_policy");
        assert!(run(&bad).is_err());
    }
    fn input() -> Value {
        json!({"schema":"tomoai.parametric-building/1","building_key":"generic","basis":"explicit_concept_assumption","unit_centerline_mm":[4000,5000],"wall_thickness_mm":240,"max_wall_thickness_mm":400,"wall_height_mm":2750,"slab_mm":250,"roof_mm":250,"unit_stations_mm":[0,4400],"floors":[[0,1],[1,0]],"variants":[{"opening_x_mm":1250,"opening_width_mm":1250,"opening_sill_mm":0,"opening_height_mm":2000,"rgb":[160,50,70]},{"opening_x_mm":1000,"opening_width_mm":1750,"opening_sill_mm":500,"opening_height_mm":1750,"rgb":[60,90,180]}],"frame_stations_mm":[125,4375,8250],"frame_height_mm":3000,"post_mm":250,"beam_height_mm":250,"deck_mm":250})
    }
    fn run(v: &Value) -> Result<Value> {
        prepare(&serde_json::to_vec(v).unwrap())
    }
    fn worlds(v: &Value) -> &Vec<Value> {
        v["component_layout_plan"]["world_components"]
            .as_array()
            .unwrap()
    }
    type Box3 = ([i64; 3], [i64; 3]);
    fn bounds(v: &Value) -> Box3 {
        let lo: [i64; 3] = serde_json::from_value(v["origin_mm"].clone()).unwrap();
        let sz: [i64; 3] = serde_json::from_value(v["size_mm"].clone()).unwrap();
        (lo, std::array::from_fn(|i| lo[i] + sz[i]))
    }
    fn leaf_opt(p: &Value, instance: &str, part: &str) -> Option<Box3> {
        let suffix = format!("-{part}-000-000-000");
        let mut rows = worlds(p).iter().filter(|v| {
            v["instance"].as_str() == Some(instance)
                && v["definition_body"].as_str().unwrap().ends_with(&suffix)
        });
        let row = rows.next();
        assert!(rows.next().is_none());
        row.map(|x| bounds(&x["bounds_mm"]))
    }
    fn leaf(p: &Value, instance: &str, part: &str) -> Box3 {
        leaf_opt(p, instance, part).expect("actual compiled occurrence")
    }
    fn overlap(a: Box3, b: Box3, axis: usize) -> i64 {
        (a.1[axis].min(b.1[axis]) - a.0[axis].max(b.0[axis])).max(0)
    }
    fn face(a: Box3, b: Box3, axis: usize) -> i128 {
        if a.1[axis] != b.0[axis] && b.1[axis] != a.0[axis] {
            return 0;
        }
        (0..3)
            .filter(|&i| i != axis)
            .map(|i| i128::from(overlap(a, b, i)))
            .product()
    }
    fn volume_intersection(a: Box3, b: Box3) -> i128 {
        (0..3).map(|i| i128::from(overlap(a, b, i))).product()
    }
    fn area(a: Box3) -> i128 {
        i128::from(a.1[0] - a.0[0]) * i128::from(a.1[1] - a.0[1])
    }
    fn vol(a: Box3) -> i128 {
        area(a) * i128::from(a.1[2] - a.0[2])
    }
    #[test]
    fn two_buildings_and_parameter_identity() {
        let a = input();
        let p = run(&a).unwrap();
        assert_eq!(worlds(&p).len(), 41);
        assert_eq!(p["execution_authorized"], false);
        assert_eq!(
            p["component_layout_plan"]["document_manifest_template"]["groups"]
                .as_array()
                .unwrap()
                .len(),
            4
        );
        let mut b = a.clone();
        b["wall_thickness_mm"] = json!(200);
        let q = run(&b).unwrap();
        assert_eq!(worlds(&q).len(), 41);
        let rows = worlds(&p).iter().zip(worlds(&q));
        let mut changed = 0;
        for (x, y) in rows {
            assert_eq!(x["instance"], y["instance"]);
            assert_eq!(x["definition_body"], y["definition_body"]);
            if x["bounds_mm"] != y["bounds_mm"] {
                changed += 1;
                assert!(x["instance"].as_str().unwrap().starts_with("unit-"));
            }
        }
        assert_eq!(changed, 26);
        assert_eq!(
            p["side_wall_blueprint"]["wall_bindings"][0]["centerline_start_mm"],
            q["side_wall_blueprint"]["wall_bindings"][0]["centerline_start_mm"]
        );
        let mut c = a;
        c["unit_stations_mm"] = json!([0, 4400, 8800]);
        c["floors"] = json!([[0, 1, 0]]);
        c["frame_stations_mm"] = json!([125, 4400, 8800]);
        c["roof_mm"] = json!(375);
        let c = run(&c).unwrap();
        assert_eq!(worlds(&c).len(), 33);
    }
    #[test]
    fn fail_closed() {
        let a = input();
        for (key, value) in [
            ("unit_stations_mm", json!([0, 4250])),
            ("unit_stations_mm", json!([0, 4500])),
            ("frame_stations_mm", json!([0, 100])),
            ("wall_thickness_mm", json!(241)),
            ("floors", json!([[0, 2]])),
            ("frame_height_mm", json!(250)),
            ("slab_mm", json!(i64::MAX)),
            ("basis", json!("surveyed")),
        ] {
            let mut b = a.clone();
            b[key] = value;
            assert!(run(&b).is_err(), "{key}");
        }
        let mut b = a.clone();
        b["variants"][0]["opening_width_mm"] = json!(3000);
        assert!(run(&b).is_err());
        let mut b = a;
        b["variants"][1]["opening_sill_mm"] = json!(1001);
        assert!(run(&b).is_err());
    }
    #[test]
    fn complete_nominal_seams_and_protected_air() {
        for t in [240_i64, 200] {
            let mut v = input();
            v["wall_thickness_mm"] = json!(t);
            let p = run(&v).unwrap();
            let h = 2750_i128;
            let all = worlds(&p)
                .iter()
                .map(|w| bounds(&w["bounds_mm"]))
                .collect::<Vec<_>>();
            let expected = if t == 240 {
                95_258_550_000i128
            } else {
                87_818_750_000i128
            };
            assert_eq!(all.iter().copied().map(vol).sum::<i128>(), expected);
            for (i, &a) in all.iter().enumerate() {
                for &b in &all[..i] {
                    assert_eq!(volume_intersection(a, b), 0);
                }
            }
            for j in 0..2 {
                for i in 0..2i64 {
                    let key = format!("unit-{j}-{i}");
                    let l = leaf(&p, &key, "left");
                    let r = leaf(&p, &key, "right");
                    let rear = leaf(&p, &key, "rear");
                    let fl = leaf(&p, &key, "front-l");
                    let fr = leaf(&p, &key, "front-r");
                    let hd = leaf(&p, &key, "header");
                    let slab = leaf(&p, &key, "slab");
                    for (a, b) in [(l, rear), (r, rear), (l, fl), (r, fr)] {
                        assert_eq!(face(a, b, 0), i128::from(t) * h);
                        assert_eq!(volume_intersection(a, b), 0);
                    }
                    assert_eq!(l.0[0] + l.1[0], 2 * 4400 * i);
                    assert_eq!(r.0[0] + r.1[0], 2 * (4400 * i + 4000));
                    assert_eq!((l.0[1], l.1[1]), (-200, 5200));
                    for a in [l, r, rear, fl, fr] {
                        assert_eq!(face(slab, a, 2), area(a));
                    }
                    let above = if j == 0 {
                        leaf(&p, &format!("unit-1-{i}"), "slab")
                    } else {
                        leaf(&p, "roof-instance", "roof")
                    };
                    for a in [l, r, rear, fl, fr, hd] {
                        assert_eq!(face(a, above, 2), area(a));
                    }
                    let voids = p["component_layout_plan"]["world_protected_voids"]
                        .as_array()
                        .unwrap();
                    let vs = voids
                        .iter()
                        .filter(|x| x["instance"].as_str() == Some(key.as_str()))
                        .collect::<Vec<_>>();
                    assert_eq!(vs.len(), 2);
                    let air = bounds(&vs[0]["bounds_mm"]);
                    assert_eq!((air.0[1], air.1[1]), (-200, 200));
                    assert_eq!(
                        face(air, hd, 2),
                        i128::from(air.1[0] - air.0[0]) * i128::from(t)
                    );
                    if (j + i) % 2 == 1 {
                        let sill = leaf(&p, &key, "sill");
                        assert_eq!(face(sill, air, 2), area(sill));
                        assert_eq!(face(slab, sill, 2), area(sill));
                    } else {
                        assert!(leaf_opt(&p, &key, "sill").is_none());
                        assert_eq!(air.0[2], slab.1[2]);
                    }
                    for v in vs {
                        let free = bounds(&v["bounds_mm"]);
                        for &w in &all {
                            assert_eq!(volume_intersection(free, w), 0);
                        }
                    }
                    if j == 0 {
                        assert_eq!(face(leaf(&p, "deck-instance", "deck"), slab, 2), area(slab));
                    }
                }
                assert_eq!(
                    face(
                        leaf(&p, &format!("unit-{j}-0"), "slab"),
                        leaf(&p, &format!("unit-{j}-1"), "slab"),
                        0
                    ),
                    5400 * 250
                );
            }
            for i in 0..3 {
                let k = format!("frame-{i}");
                let beam = leaf(&p, &k, "beam");
                for post in ["post-a", "post-b"] {
                    assert_eq!(face(leaf(&p, &k, post), beam, 2), 250 * 250);
                }
                assert_eq!(face(beam, leaf(&p, "deck-instance", "deck"), 2), 250 * 5400);
            }
            let manifest = &p["component_layout_plan"]["document_manifest_template"];
            assert!(manifest["checkpoint_sha256"].is_null());
            let defs = manifest["prototypes"].as_array().unwrap();
            for (k, n) in [("unit-0", 7), ("unit-1", 8)] {
                let d = defs.iter().find(|d| d["key"] == k).unwrap();
                assert_eq!(d["members"].as_array().unwrap().len(), n);
                assert_eq!(d["instances"].as_array().unwrap().len(), 2);
            }
        }
    }
}

/// Compiled, selected-only change. Never accepts model-supplied native commands.
pub(crate) struct WallSeedDelta {
    next: Value,
    selected: std::collections::BTreeSet<String>,
    stage: Value,
    moves: BTreeMap<String, ([i64; 3], [i64; 3])>,
}
impl WallSeedDelta {
    pub(crate) fn next(&self) -> &Value {
        &self.next
    }
    pub(crate) fn selected(&self) -> &std::collections::BTreeSet<String> {
        &self.selected
    }
    pub(crate) fn moves(&self) -> &BTreeMap<String, ([i64; 3], [i64; 3])> {
        &self.moves
    }
    pub(crate) fn stage(&self) -> &Value {
        &self.stage
    }
}
fn delta_rows(v: &Value) -> Result<&[Value]> {
    v.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| bad("missing compiler rows"))
}
fn delta_text(v: &Value) -> Result<&str> {
    v.as_str().ok_or_else(|| bad("missing compiler key"))
}
fn delta_encode(v: &Value) -> Result<Vec<u8>> {
    serde_json::to_vec(v).map_err(|_| bad("cannot serialize seed delta"))
}
fn by_id(rows: &[Value]) -> Result<std::collections::BTreeMap<String, Value>> {
    let mut m = std::collections::BTreeMap::new();
    for row in rows {
        if m.insert(delta_text(&row["id"])?.to_owned(), row.clone())
            .is_some()
        {
            return Err(bad("duplicate compiler body ID"));
        }
    }
    Ok(m)
}
fn world_map(layout: &Value) -> Result<std::collections::BTreeMap<(String, String), Value>> {
    let mut m = std::collections::BTreeMap::new();
    for row in delta_rows(&layout["world_components"])? {
        let k = (
            delta_text(&row["instance"])?.to_owned(),
            delta_text(&row["definition_body"])?.to_owned(),
        );
        if m.insert(k, row.clone()).is_some() {
            return Err(bad("duplicate compiler occurrence"));
        }
    }
    Ok(m)
}
pub(crate) fn delta_commands(
    assembly: &Value,
) -> Result<std::collections::BTreeMap<String, Value>> {
    let mut all = Vec::new();
    for batch in delta_rows(&assembly["batches"])? {
        for cmd in delta_rows(&batch["commands"])? {
            if cmd["type"] != "box" {
                return Err(bad("only existing box compiler seeds are eligible"));
            }
            all.push(cmd.clone());
        }
    }
    by_id(&all)
}

fn datums_from_plan(p: &Value) -> Result<LayoutDatums> {
    let mm3 = |v: &Value| -> Result<[i64; 3]> {
        serde_json::from_value(v.clone()).map_err(|_| bad("datum triple"))
    };
    let req = &p["component_layout_request"];
    let man = &p["component_layout_plan"]["document_manifest_template"];
    let mut prot = BTreeMap::new();
    let mut roots = BTreeMap::new();
    for x in delta_rows(&req["prototypes"])? {
        let k = delta_text(&x["key"])?.to_owned();
        if prot.insert(k, mm3(&x["local_min_mm"])?).is_some() {
            return Err(bad("duplicate datum prototype"));
        }
    }
    for x in delta_rows(&req["instances"])? {
        let k = delta_text(&x["key"])?.to_owned();
        let pk = delta_text(&x["prototype"])?.to_owned();
        if roots.insert(k, (pk, mm3(&x["origin_mm"])?)).is_some() {
            return Err(bad("duplicate datum root"));
        }
    }
    let mut out = LayoutDatums::new();
    let mut seen = BTreeSet::new();
    for x in delta_rows(&man["prototypes"])? {
        let k = delta_text(&x["key"])?.to_owned();
        let lo = *prot.get(&k).ok_or_else(|| bad("unknown datum prototype"))?;
        if out.contains_key(&k) {
            return Err(bad("duplicate datum manifest prototype"));
        }
        let mut stage = None;
        for i in delta_rows(&x["instances"])? {
            let name = delta_text(&i["key"])?.to_owned();
            let (owner, origin) = roots.get(&name).ok_or_else(|| bad("unknown datum root"))?;
            if owner != &k || !seen.insert(name) {
                return Err(bad("datum ownership"));
            }
            let t = mm3(&i["translation_mm"])?;
            let mut z = [0; 3];
            for j in 0..3 {
                z[j] = origin[j]
                    .checked_add(lo[j])
                    .and_then(|a| a.checked_sub(t[j]))
                    .ok_or_else(|| bad("datum overflow"))?;
            }
            if z[1] != 0 || z[2] != 0 || z[0] < 0 || stage.is_some_and(|v| v != z) {
                return Err(bad("inconsistent fixed datum"));
            }
            stage = Some(z);
        }
        out.insert(k, (lo, stage.ok_or_else(|| bad("unused datum prototype"))?));
    }
    if out.len() != prot.len() || seen.len() != roots.len() {
        return Err(bad("incomplete datum coverage"));
    }
    Ok(out)
}

pub(crate) fn prepare_wall_seed_delta(
    raw_old: &[u8],
    old_plan: &Value,
    thickness_mm: i64,
) -> Result<WallSeedDelta> {
    let datums = datums_from_plan(old_plan)?;
    let old = prepare_at_datums(raw_old, Some(&datums))?;
    if &old != old_plan
        || old["schema"] != "tomoai.parametric-building-plan/1"
        || old["execution_authorized"] != false
        || old["recipe"]["wall_thickness_mm"] == thickness_mm
    {
        return Err(bad("source compiler plan changed or parameter no-op"));
    }
    let mut recipe = old["recipe"].clone();
    recipe["wall_thickness_mm"] = json!(thickness_mm);
    let next = prepare_at_datums(&delta_encode(&recipe)?, Some(&datums))?;
    prepare_seed_delta(old, next)
}

fn prepare_seed_delta(old: Value, next: Value) -> Result<WallSeedDelta> {
    let a = &old["component_layout_plan"];
    let b = &next["component_layout_plan"];
    if a["document_manifest_template"] != b["document_manifest_template"]
        || b["evidence"]["state"] != "explicit_concept"
    {
        return Err(bad("parameter edit changes logical document identity"));
    }
    let wa = world_map(a)?;
    let wb = world_map(b)?;
    if wa.keys().ne(wb.keys()) {
        return Err(bad("parameter edit changes occurrence coverage"));
    }
    let mut selected = std::collections::BTreeSet::new();
    for (k, x) in &wa {
        let y = &wb[k];
        if x["instance"] != y["instance"]
            || x["definition_body"] != y["definition_body"]
            || x["group"] != y["group"]
        {
            return Err(bad("parameter edit changes ownership"));
        }
        if x["bounds_mm"] != y["bounds_mm"] {
            selected.insert(k.1.clone());
        }
    }
    if !(1..=64).contains(&selected.len()) {
        return Err(bad("empty or over-budget selected wall seeds"));
    }
    let ca = by_id(delta_rows(&a["assembly_plan"]["components"])?)?;
    let cb = by_id(delta_rows(&b["assembly_plan"]["components"])?)?;
    let pa = delta_commands(&a["assembly_plan"])?;
    let pb = delta_commands(&b["assembly_plan"])?;
    if ca.keys().ne(cb.keys()) || ca.keys().ne(pa.keys()) || pa.keys().ne(pb.keys()) {
        return Err(bad("seed identity coverage differs"));
    }
    let actual = pa
        .keys()
        .filter(|id| pa.get(*id) != pb.get(*id))
        .cloned()
        .collect::<std::collections::BTreeSet<_>>();
    if actual != selected
        || selected
            .iter()
            .any(|id| ca[id]["role"] != "wall" || cb[id]["role"] != "wall")
        || ca
            .iter()
            .any(|(id, row)| !selected.contains(id) && row != &cb[id])
    {
        return Err(bad("parameter changes a non-wall or protected seed"));
    }
    let components = delta_rows(&b["assembly_plan"]["components"])?
        .iter()
        .filter(|r| r["id"].as_str().is_some_and(|k| selected.contains(k)))
        .cloned()
        .collect::<Vec<_>>();
    let commands = pb
        .iter()
        .filter(|(k, _)| selected.contains(*k))
        .map(|(_, v)| v.clone())
        .collect::<Vec<_>>();
    let mut claims = std::collections::BTreeSet::new();
    for row in &components {
        for claim in delta_rows(&row["claims"])? {
            claims.insert(delta_text(claim)?.to_owned());
        }
    }
    let mut stage = b["assembly_plan"].clone();
    let filtered_claims = delta_rows(&stage["claims"])?
        .iter()
        .filter(|r| r["id"].as_str().is_some_and(|k| claims.contains(k)))
        .cloned()
        .collect::<Vec<_>>();
    stage["component_count"] = json!(selected.len());
    stage["components"] = json!(components);
    stage["claims"] = json!(filtered_claims);
    stage["batches"] =
        json!([{"schema":"tomo.cli.kernel-batch/1","expected_revision":0,"commands":commands}]);
    stage["protected_voids"] = json!([]);
    stage["scope"] = json!("selected_wall_seed_delta_not_a_document");
    Ok(WallSeedDelta {
        next,
        selected,
        stage,
        moves: BTreeMap::new(),
    })
}

/// Display only verified concept parameters; availability is not write authority.
pub(crate) fn building_controls(
    plan: &Value,
    stage_count: usize,
    history_at_head: bool,
) -> Result<Value> {
    if plan["schema"] != "tomoai.parametric-building-plan/1"
        || plan["execution_authorized"] != false
        || stage_count > 8
    {
        return Err(bad("verified building controls required"));
    }
    let r = &plan["recipe"];
    let mm = |v: &Value| {
        v.as_i64()
            .filter(|&x| dim(x))
            .ok_or_else(|| bad("verified building dimension absent"))
    };
    let t = mm(&r["wall_thickness_mm"])?;
    let max = mm(&r["max_wall_thickness_mm"])?;
    let h = mm(&r["wall_height_mm"])?;
    let slab = mm(&r["slab_mm"])?;
    let level = h
        .checked_add(slab)
        .ok_or_else(|| bad("floor height overflow"))?;
    let w = mm(&r["unit_centerline_mm"][0])?;
    if t < 20 || t > max || t % 2 != 0 {
        return Err(bad("verified wall control invalid"));
    }
    let mut rows = vec![
        json!({"parameter":"wall_thickness","label_zh":"墙厚","current_mm":t,"minimum_mm":20,"maximum_mm":max,"step_mm":2,"state":if history_at_head&&stage_count<8{"isolated_review_available"}else{"isolated_history_unavailable"},"action":"prepare_and_confirm_wall_advance","execution_authorized":false}),
    ];
    for (i, v) in delta_rows(&r["variants"])?.iter().enumerate() {
        rows.push(json!({"parameter":"opening_width","variant_1based":i+1,"label_zh":format!("立面变体{}窗洞宽度",i+1),"current_mm":mm(&v["opening_width_mm"])?,"scope":"all_occurrences_of_variant","state":if history_at_head&&stage_count<8&&r["schema"]=="tomoai.parametric-building/2"{"isolated_review_available"}else{"isolated_history_unavailable"},"action":"prepare_and_confirm_opening_width","execution_authorized":false}));
    }
    let floor_available =
        history_at_head && stage_count < 8 && r["schema"] == "tomoai.parametric-building/2";
    rows.push(json!({"parameter":"floor_to_floor_height","label_zh":"层高","current_mm":level,"wall_height_mm":h,"slab_mm":slab,"step_mm":125,"step_origin_mm":level,"state":if floor_available {"isolated_review_available"} else {"isolated_history_unavailable"},"editable":floor_available,"scope":"all_building_floors_and_roof","action":"prepare_and_confirm_floor_height","execution_authorized":false}));
    let bay_available = floor_available;
    rows.push(json!({"parameter":"bay_width","label_zh":"住宅开间（固定底部门架）","current_mm":w,"step_mm":125,"step_origin_mm":w,"state":if bay_available {"isolated_review_available"}else{"isolated_history_unavailable"},"editable":bay_available,"action":"prepare_and_confirm_bay_width","frame_station_policy_required":"fixed_world_positions","scope":"all_building_bays_fixed_frame_stations","structural_verified":false,"execution_authorized":false}));
    Ok(json!(rows))
}

/// Only the chosen facade definition's opening width; never changes a station or owner.
pub(crate) fn prepare_opening_width_seed_delta(
    raw_old: &[u8],
    old_plan: &Value,
    variant: usize,
    expected_width_mm: i64,
    target_width_mm: i64,
) -> Result<WallSeedDelta> {
    let datums = datums_from_plan(old_plan)?;
    let old = prepare_connected_at_datums(raw_old, Some(&datums))?;
    if &old != old_plan
        || old["execution_authorized"] != false
        || expected_width_mm == target_width_mm
    {
        return Err(bad("stale or no-op opening edit"));
    }
    let mut recipe = old["recipe"].clone();
    let v = recipe["variants"]
        .as_array_mut()
        .and_then(|a| a.get_mut(variant))
        .ok_or_else(|| bad("unknown opening variant"))?;
    if v["opening_width_mm"].as_i64() != Some(expected_width_mm) {
        return Err(bad("stale opening width"));
    }
    v["opening_width_mm"] = json!(target_width_mm);
    let next = prepare_connected_at_datums(&delta_encode(&recipe)?, Some(&datums))?;
    let mut affected = BTreeSet::new();
    for (j, f) in delta_rows(&recipe["floors"])?.iter().enumerate() {
        for (i, x) in delta_rows(f)?.iter().enumerate() {
            if x.as_u64() == Some(variant as u64) {
                affected.insert(format!("unit-{j}-{i}"));
            }
        }
    }
    if affected.is_empty() {
        return Err(bad("unused opening variant"));
    }
    let a = &old["component_layout_plan"];
    let b = &next["component_layout_plan"];
    let wa = world_map(a)?;
    let wb = world_map(b)?;
    if wa.keys().ne(wb.keys()) {
        return Err(bad("opening edit changed occurrence coverage"));
    }
    let mut changed = BTreeSet::new();
    for (k, x) in &wa {
        if x != &wb[k] {
            if !affected.contains(&k.0) {
                return Err(bad("opening edit touched unrelated occurrence"));
            }
            changed.insert(k.0.clone());
        }
    }
    if changed != affected {
        return Err(bad("opening edit omitted a variant occurrence"));
    }
    let va = delta_rows(&a["world_protected_voids"])?;
    let vb = delta_rows(&b["world_protected_voids"])?;
    if va.len() != vb.len() {
        return Err(bad("opening edit changed void coverage"));
    }
    let mut aperture_changed = BTreeSet::new();
    for (x, y) in va.iter().zip(vb) {
        if x["instance"] != y["instance"] {
            return Err(bad("opening void ownership differs"));
        }
        if x != y {
            let k = delta_text(&x["instance"])?;
            if !affected.contains(k) || !aperture_changed.insert(k.to_owned()) {
                return Err(bad("opening edit touched non-aperture or multiple voids"));
            }
        }
    }
    if aperture_changed != affected {
        return Err(bad("opening edit omitted aperture void"));
    }
    let mut delta = prepare_seed_delta(old, next)?;
    delta.stage["scope"] = json!("selected_opening_width_seed_delta_not_a_document");
    Ok(delta)
}

/// Output-only natural-language parameter goal. The host, not the parser, binds a draft.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "parameter", rename_all = "snake_case")]
pub enum BuildingParameterGoal {
    WallThickness { target_mm: i64 },
    OpeningWidth { variant_1based: u8, target_mm: i64 },
    FloorToFloorHeight { target_mm: i64 },
    BayWidth { target_mm: i64 },
}
pub(crate) fn parameter_exact_mm(n: &str, u: &str) -> Option<i64> {
    let p = if matches!(u, "米" | "m") || u.starts_with("met") {
        3
    } else if matches!(u, "厘米" | "cm") || u.starts_with("centimet") {
        1
    } else if matches!(u, "毫米" | "公厘" | "mm") || u.starts_with("millimet") {
        0
    } else {
        return None;
    };
    crate::cad_height_reply::exact_mm(n, p)
        .ok()
        .and_then(|x| i64::try_from(x).ok())
        .filter(|&x| dim(x))
}
pub fn recognize_parameter_goal(input: &str) -> Result<Option<BuildingParameterGoal>> {
    use std::sync::OnceLock;
    static D: OnceLock<regex::Regex> = OnceLock::new();
    static O: OnceLock<regex::Regex> = OnceLock::new();
    let d=D.get_or_init(||regex::Regex::new(r"^\s*(?:(?:把|将)当前隔离建筑(?:的)?|(?:set|change)\s+(?:the\s+)?current isolated building(?:'s)?\s+)(墙厚|层高|开间|wall thickness|floor-to-floor height|storey height|bay width)(?:改为|改成|调为|调到|改|\s+to)\s*([0-9]{1,6}(?:\.[0-9]{1,6})?)\s*(毫米|公厘|厘米|米|millimet(?:er|re)s?|centimet(?:er|re)s?|met(?:er|re)s?|mm|cm|m)\s*[。.]?\s*$").expect("parameter grammar"));
    let o=O.get_or_init(||regex::Regex::new(r"^\s*(?:(?:把|将)当前隔离建筑(?:的)?立面变体|(?:set|change)\s+(?:the\s+)?current isolated building(?:'s)?\s+facade variant\s+)([1-4])(?:(?:窗洞宽度|窗宽|窗(?:的)?宽度)(?:改为|改成|调为|调到|改)|\s+(?:opening width|window opening width)\s+to)\s*([0-9]{1,6}(?:\.[0-9]{1,6})?)\s*(毫米|公厘|厘米|米|millimet(?:er|re)s?|centimet(?:er|re)s?|met(?:er|re)s?|mm|cm|m)\s*[。.]?\s*$").expect("opening grammar"));
    if input.len() > 8192 {
        return Err(bad("bounded building parameter intent required"));
    }
    let s = crate::planner::normalize_width(input);
    if let Some(c) = d.captures(&s) {
        let Some(target_mm) = parameter_exact_mm(&c[2], &c[3]) else {
            return Ok(None);
        };
        return Ok(Some(match &c[1] {
            "墙厚" | "wall thickness" => {
                if !(20..=1000).contains(&target_mm) || target_mm % 2 != 0 {
                    return Err(bad("墙厚须20至1000毫米且偶数"));
                }
                BuildingParameterGoal::WallThickness { target_mm }
            }
            "层高" | "floor-to-floor height" | "storey height" => {
                BuildingParameterGoal::FloorToFloorHeight { target_mm }
            }
            "开间" | "bay width" => BuildingParameterGoal::BayWidth { target_mm },
            _ => return Err(bad("未知建筑参数")),
        }));
    }
    if let Some(c) = o.captures(&s) {
        let variant_1based = c[1]
            .parse::<u8>()
            .map_err(|_| bad("需要明确立面变体1至4"))?;
        let Some(target_mm) = parameter_exact_mm(&c[2], &c[3]) else {
            return Ok(None);
        };
        return Ok(Some(BuildingParameterGoal::OpeningWidth {
            variant_1based,
            target_mm,
        }));
    }
    Ok(None)
}

/// Whole-building height change with fixed local seed datums and exact root Z translations.
pub(crate) fn prepare_floor_height_seed_delta(
    raw_old: &[u8],
    old_plan: &Value,
    expected: i64,
    target: i64,
) -> Result<WallSeedDelta> {
    let datums = datums_from_plan(old_plan)?;
    let old = prepare_connected_at_datums(raw_old, Some(&datums))?;
    if &old != old_plan || old["execution_authorized"] != false || expected == target {
        return Err(bad("stale or no-op floor height"));
    }
    let mut recipe = old["recipe"].clone();
    let slab = recipe["slab_mm"].as_i64().ok_or_else(|| bad("slab"))?;
    let h = recipe["wall_height_mm"]
        .as_i64()
        .ok_or_else(|| bad("wall height"))?;
    if h.checked_add(slab) != Some(expected) {
        return Err(bad("stale floor height"));
    }
    let change = target
        .checked_sub(expected)
        .ok_or_else(|| bad("height overflow"))?;
    if change % 125 != 0 {
        return Err(bad("exact floor increment requires 125mm multiple"));
    }
    recipe["wall_height_mm"] = json!(target
        .checked_sub(slab)
        .ok_or_else(|| bad("height overflow"))?);
    let next = prepare_connected_at_datums(&delta_encode(&recipe)?, Some(&datums))?;
    let nf = delta_rows(&recipe["floors"])?.len();
    let a = &old["component_layout_plan"];
    let b = &next["component_layout_plan"];
    let mut ma = a["document_manifest_template"].clone();
    let mb = &b["document_manifest_template"];
    let bp = delta_rows(&mb["prototypes"])?;
    let ap = ma["prototypes"]
        .as_array_mut()
        .ok_or_else(|| bad("prototype table"))?;
    if ap.len() != bp.len() {
        return Err(bad("prototype coverage"));
    }
    let mut moves = BTreeMap::new();
    let mut names = BTreeSet::new();
    for (p, q) in ap.iter_mut().zip(bp) {
        let qi = delta_rows(&q["instances"])?;
        let pi = p["instances"]
            .as_array_mut()
            .ok_or_else(|| bad("instance table"))?;
        if pi.len() != qi.len() {
            return Err(bad("root coverage"));
        }
        for (i, j) in pi.iter_mut().zip(qi) {
            let k = delta_text(&i["key"])?.to_owned();
            if !names.insert(k.clone()) || i["key"] != j["key"] {
                return Err(bad("root key"));
            }
            let x: [i64; 3] = serde_json::from_value(i["translation_mm"].clone())
                .map_err(|_| bad("root translation"))?;
            let y: [i64; 3] = serde_json::from_value(j["translation_mm"].clone())
                .map_err(|_| bad("root translation"))?;
            let f = if k == "roof-instance" {
                nf
            } else if k.starts_with("slab-") || k.starts_with("party-") || k.starts_with("unit-") {
                k.split('-')
                    .nth(1)
                    .and_then(|s| s.parse::<usize>().ok())
                    .filter(|f| *f < nf)
                    .ok_or_else(|| bad("floor ownership"))?
            } else {
                0
            };
            if x[..2] != y[..2]
                || x[2].checked_add(
                    change
                        .checked_mul(f as i64)
                        .ok_or_else(|| bad("move overflow"))?,
                ) != Some(y[2])
            {
                return Err(bad("inconsistent floor station"));
            }
            if x != y {
                moves.insert(k, (x, y));
            }
            i["translation_mm"] = j["translation_mm"].clone();
        }
    }
    if &ma != mb || moves.is_empty() {
        return Err(bad("manifest identity or empty floor move"));
    }
    let ca = by_id(delta_rows(&a["assembly_plan"]["components"])?)?;
    let cb = by_id(delta_rows(&b["assembly_plan"]["components"])?)?;
    let pa = delta_commands(&a["assembly_plan"])?;
    let pb = delta_commands(&b["assembly_plan"])?;
    if ca.keys().ne(cb.keys()) || ca.keys().ne(pa.keys()) || pa.keys().ne(pb.keys()) {
        return Err(bad("seed coverage"));
    }
    let selected = pa
        .keys()
        .filter(|id| pa.get(*id) != pb.get(*id))
        .cloned()
        .collect::<BTreeSet<_>>();
    if !(1..=64).contains(&selected.len()) {
        return Err(bad("floor geometry seed budget"));
    }
    for (id, c) in &pa {
        if selected.contains(id) {
            let mut x = c.clone();
            x["height"] = pb[id]["height"].clone();
            if x != pb[id] || ca[id]["role"] != "wall" || cb[id]["role"] != "wall" {
                return Err(bad("floor edit changed nonheight seed"));
            }
        } else if ca[id] != cb[id] {
            return Err(bad("unselected seed changed"));
        }
    }
    let wa = world_map(a)?;
    let wb = world_map(b)?;
    if wa.keys().ne(wb.keys()) {
        return Err(bad("world coverage"));
    }
    for (k, x) in &wa {
        let y = &wb[k];
        if x["group"] != y["group"]
            || (!selected.contains(&k.1) && !moves.contains_key(&k.0) && x != y)
        {
            return Err(bad("unrelated occurrence changed"));
        }
    }
    let va = delta_rows(&a["world_protected_voids"])?;
    let vb = delta_rows(&b["world_protected_voids"])?;
    if va.len() != vb.len()
        || va
            .iter()
            .zip(vb)
            .any(|(x, y)| x["instance"] != y["instance"])
    {
        return Err(bad("void coverage"));
    }
    let components = delta_rows(&b["assembly_plan"]["components"])?
        .iter()
        .filter(|r| r["id"].as_str().is_some_and(|k| selected.contains(k)))
        .cloned()
        .collect::<Vec<_>>();
    let commands = pb
        .iter()
        .filter(|(k, _)| selected.contains(*k))
        .map(|(_, v)| v.clone())
        .collect::<Vec<_>>();
    let mut claims = BTreeSet::new();
    for row in &components {
        for claim in delta_rows(&row["claims"])? {
            claims.insert(delta_text(claim)?.to_owned());
        }
    }
    let mut stage = b["assembly_plan"].clone();
    let filtered = delta_rows(&stage["claims"])?
        .iter()
        .filter(|r| r["id"].as_str().is_some_and(|k| claims.contains(k)))
        .cloned()
        .collect::<Vec<_>>();
    stage["component_count"] = json!(selected.len());
    stage["components"] = json!(components);
    stage["claims"] = json!(filtered);
    stage["batches"] =
        json!([{"schema":"tomo.cli.kernel-batch/1","expected_revision":0,"commands":commands}]);
    stage["protected_voids"] = json!([]);
    stage["scope"] = json!("selected_floor_height_seed_delta_not_a_document");
    Ok(WallSeedDelta {
        next,
        selected,
        stage,
        moves,
    })
}

#[cfg(test)]
mod floor_height_delta_tests {
    use super::*;
    #[test]
    #[ignore = "requires actual mixed building artifact"]
    fn actual_mixed_plan_compiles_floor_height_and_exact_root_targets() {
        let path = std::env::var("TOMOAI_LAYER_PRIOR_PLAN").expect("actual prior building plan");
        let raw = std::fs::read(path).unwrap();
        let old: Value = serde_json::from_slice(&raw).unwrap();
        let recipe = delta_encode(&old["recipe"]).unwrap();
        let delta = prepare_floor_height_seed_delta(&recipe, &old, 3000, 3125).unwrap();
        assert_eq!(delta.selected().len(), 9);
        assert_eq!(delta.moves().len(), 7);
        assert_eq!(delta.next()["recipe"]["wall_height_mm"], 2875);
        assert_eq!(delta.next()["recipe"]["wall_thickness_mm"], 220);
        assert_eq!(
            delta.next()["recipe"]["variants"][1]["opening_width_mm"],
            1500
        );
    }
}

#[path = "parametric_building_bay.rs"]
mod bay;
pub(crate) use bay::prepare_bay_width_seed_delta;
