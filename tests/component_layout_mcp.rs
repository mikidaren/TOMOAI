//! Real MCP subprocess test; a generic conceptual layout, not an agent benchmark.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    io::Write,
    process::{Command, Stdio},
};
fn rect(o: [i64; 3], s: [i64; 3]) -> Value {
    json!({"origin_mm":o,"size_mm":s})
}
fn request() -> Value {
    let part = |k: &str, role: &str, m: &str, o, s| json!({"key":k,"role":role,"material":m,"rect":rect(o,s),"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Unmeasured test concept."});
    json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"reading-gallery","evidence":{"kind":"explicit_concept"},"materials":[{"key":"timber","rgb":[180,144,108]},{"key":"paint","rgb":[230,230,227]}],"prototypes":[{"key":"alcove","extent_mm":[2000,1200,2000],"parts":[part("base","floor","timber",[0,0,0],[2000,1200,100]),part("left","wall","paint",[0,0,100],[100,1200,1900]),part("right","wall","paint",[1900,0,100],[100,1200,1900])],"protected_voids":[rect([100,0,100],[1800,1200,1900])]}],"instances":[{"key":"west","prototype":"alcove","group":"reading-deck","origin_mm":[0,0,0]},{"key":"east","prototype":"alcove","group":"reading-deck","origin_mm":[2000,0,0]}]})
}
fn call(id: u32, a: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"tomoai_prepare_component_layout","arguments":a}})
}
fn rpc(frames: Vec<Value>) -> Vec<String> {
    let mut p = Command::new(env!("CARGO_BIN_EXE_tomoai"))
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = p.stdin.take().unwrap();
    let writer = std::thread::spawn(move || {
        for f in frames {
            writeln!(input, "{f}").unwrap();
        }
    });
    let out = p.wait_with_output().unwrap();
    writer.join().unwrap();
    assert!(out.status.success());
    assert!(out.stderr.is_empty());
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn init() -> [Value; 3] {
    [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"layout-gate","version":"1"}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
    ]
}

#[test]
fn actual_mcp_layout_with_protected_voids_and_separate_provenance() {
    let r = request();
    let mut collision = r.clone();
    collision["instances"][1]["origin_mm"][0] = json!(1999);
    let mut injected = r.clone();
    injected["commands"] = json!([{"type":"box"}]);
    let mut photo = r.clone();
    photo["evidence"] =
        json!({"kind":"declared_photo","source_id":"archive-capture","sha256":"b".repeat(64)});
    photo["prototypes"][0]["parts"][0]["basis"] = json!("reference_image_estimate");
    let mut wrong_units = r.clone();
    wrong_units["units"] = json!("m");
    let mut blocked = r.clone();
    blocked["prototypes"][0]["protected_voids"][0]["origin_mm"][0] = json!(99);
    let frames = init()
        .into_iter()
        .chain([
            call(3, r),
            call(4, collision),
            call(5, injected),
            call(6, photo),
            call(7, wrong_units),
            call(8, blocked),
        ])
        .collect();
    let raw = rpc(frames);
    let rows = raw
        .iter()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .collect::<Vec<_>>();
    let get = |id: u64| rows.iter().find(|r| r["id"] == id).unwrap();
    let catalog = get(2)["result"]["tools"].as_array().unwrap();
    let entry = catalog
        .iter()
        .find(|r| r["name"] == "tomoai_prepare_component_layout")
        .unwrap();
    assert_eq!(entry["inputSchema"]["additionalProperties"], false);
    let planned = &get(3)["result"]["structuredContent"];
    assert_eq!(get(3)["result"]["isError"], false);
    // Captured before the change from the previous actual MCP binary, sans LF.
    let old = &raw[rows.iter().position(|r| r["id"] == 3).unwrap()];
    assert_eq!(old.len(), 4398);
    assert_eq!(
        Sha256::digest(old.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "9ead29c584c74444f005e591b22f0839e8dd0896f617d923471e16d63a8a416e"
    );
    assert_eq!(planned["world_components"].as_array().unwrap().len(), 6);
    assert_eq!(
        planned["document_manifest_template"]["bindings"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert!(planned["document_manifest_template"]["checkpoint_sha256"].is_null());
    assert_eq!(planned["actual_geometry_generated"], false);
    assert_eq!(get(4)["result"]["isError"], true);
    assert!(get(4)["result"]["structuredContent"]["message"]
        .as_str()
        .unwrap()
        .contains("overlap"));
    assert_eq!(get(5)["result"]["isError"], true);
    assert_eq!(
        get(6)["result"]["structuredContent"]["evidence"]["state"],
        "declared_only"
    );
    assert_eq!(get(7)["result"]["isError"], true);
    assert_eq!(get(8)["result"]["isError"], true);
}

#[test]
fn actual_mcp_local_origin_preserves_world_bounds_and_native_occurrences() {
    let legacy = request();
    let mut shifted = legacy.clone();
    let min = [-500, 200, -300];
    let p = &mut shifted["prototypes"][0];
    p["local_min_mm"] = json!(min);
    let update = |origin: &mut Value, sign: i64| {
        for (i, delta) in min.iter().enumerate() {
            origin[i] = json!(origin[i].as_i64().unwrap() + sign * delta);
        }
    };
    for part in p["parts"].as_array_mut().unwrap() {
        update(&mut part["rect"]["origin_mm"], 1);
    }
    for void in p["protected_voids"].as_array_mut().unwrap() {
        update(&mut void["origin_mm"], 1);
    }
    for i in shifted["instances"].as_array_mut().unwrap() {
        update(&mut i["origin_mm"], -1);
    }

    let mut two = shifted.clone();
    let mut extra = legacy["prototypes"][0].clone();
    extra["key"] = json!("z-peer");
    extra["extent_mm"] = json!([500, 500, 500]);
    extra["local_min_mm"] = json!([-250, -125, 0]);
    let mut part = extra["parts"][0].clone();
    part["rect"] = rect([-250, -125, 0], [500, 500, 500]);
    extra["parts"] = json!([part]);
    extra["protected_voids"] = json!([]);
    two["prototypes"].as_array_mut().unwrap().push(extra);
    two["instances"].as_array_mut().unwrap().push(json!({
        "key":"peer","prototype":"z-peer","group":"reading-deck","origin_mm":[4500,-500,0]
    }));

    let mut null = shifted.clone();
    null["prototypes"][0]["local_min_mm"] = Value::Null;
    let mut outside = shifted.clone();
    outside["prototypes"][0]["parts"][1]["repeats"] = json!([{"axis":0,"count":2,"pitch_mm":1950}]);
    let mut world_bad = shifted.clone();
    world_bad["instances"][1]["origin_mm"][0] = json!(999999000);
    let mut bad_domain = shifted.clone();
    bad_domain["prototypes"][0]["local_min_mm"][0] = json!(999999999);
    let mut void_before_min = shifted.clone();
    void_before_min["prototypes"][0]["protected_voids"][0]["origin_mm"][1] = json!(199);

    let frames = init()
        .into_iter()
        .chain([
            call(3, legacy),
            call(4, shifted),
            call(5, two),
            call(6, null),
            call(7, outside),
            call(8, world_bad),
            call(9, bad_domain),
            call(10, void_before_min),
        ])
        .collect();
    let rows = rpc(frames)
        .into_iter()
        .map(|l| serde_json::from_str::<Value>(&l).unwrap())
        .collect::<Vec<_>>();
    let get = |id: u64| rows.iter().find(|r| r["id"] == id).unwrap();
    let catalog = get(2)["result"]["tools"].as_array().unwrap();
    let entry = catalog
        .iter()
        .find(|r| r["name"] == "tomoai_prepare_component_layout")
        .unwrap();
    let proto = &entry["inputSchema"]["properties"]["prototypes"]["items"];
    assert_eq!(proto["properties"]["local_min_mm"]["type"], "array");
    assert!(!proto["required"]
        .as_array()
        .unwrap()
        .contains(&json!("local_min_mm")));
    let result = |id| &get(id)["result"]["structuredContent"];
    for id in 3..=5 {
        assert_eq!(get(id)["result"]["isError"], false, "{}", result(id));
    }
    assert_eq!(result(3), result(4)); // zero-origin equivalent, boundary contact retained.
    let r = result(5);
    let peer = r["world_components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["instance"] == "peer")
        .unwrap();
    assert_eq!(peer["bounds_mm"], rect([4250, -625, 0], [500, 500, 500]));
    let body = r["assembly_plan"]["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == peer["definition_body"])
        .unwrap();
    assert_eq!(body["origin_mm"], json!([2000, 0, 0]));
    assert_eq!(
        r["document_manifest_template"]["prototypes"][1]["instances"][0]["translation_mm"],
        json!([2250, -625, 0])
    );
    for (id, expected) in [
        (6, "invalid component layout fields"),
        (7, "prototype 'alcove' part 'left' repeat 1: axis x actual [1450, 1550] mm, expected within [-500, 1500]"),
        (8, "instance 'east' prototype 'alcove' protected void 0: axis x actual [999998600, 1000000400] mm"),
        (9, "prototype 'alcove' local domain: axis x actual [999999999, 1000001999] mm"),
        (10, "prototype 'alcove' protected void 0: axis y actual [199, 1399] mm, expected within [200, 1400]"),
    ] {
        assert_eq!(get(id)["result"]["isError"], true);
        assert!(result(id)["message"].as_str().unwrap().contains(expected), "{}", result(id));
    }
}

#[test]
fn actual_mcp_checks_only_explicit_nominal_support_graphs() {
    let k = |i: &str, p: &str| json!({"instance":i,"part":p,"repeat_index":0});
    let edge = |a, b| json!({"kind":"vertical_bearing","support":a,"supported":b});
    let mut r = request();
    r["instances"][1]["origin_mm"][0] = json!(2500);
    r["support_graph"] = json!({"schema":"tomoai.component-support-graph/1",
        "anchors":[k("west","base"),k("east","base")],
        "relations":[edge(k("west","base"),k("west","left")),edge(k("west","base"),k("west","right")),
            edge(k("east","base"),k("east","left")),edge(k("east","base"),k("east","right"))]});
    let mut perm = r.clone();
    for key in ["anchors", "relations"] {
        perm["support_graph"][key].as_array_mut().unwrap().reverse();
    }
    let mut missing_anchor = r.clone();
    missing_anchor["support_graph"]["anchors"]
        .as_array_mut()
        .unwrap()
        .pop();
    let mut false_support = r.clone();
    false_support["support_graph"]["relations"][0]["support"] = k("east", "base");
    let mut foreign = r.clone();
    foreign["support_graph"]["relations"][0]["supported"] = k("elsewhere", "left");
    let mut cycle = r.clone();
    cycle["support_graph"]["relations"]
        .as_array_mut()
        .unwrap()
        .remove(1);
    cycle["support_graph"]["relations"]
        .as_array_mut()
        .unwrap()
        .push(edge(k("west", "left"), k("west", "right")));
    cycle["support_graph"]["relations"]
        .as_array_mut()
        .unwrap()
        .push(edge(k("west", "right"), k("west", "base")));
    let mut null = r.clone();
    null["support_graph"] = Value::Null;
    let mut undeclared = r.clone();
    undeclared["instances"][1]["origin_mm"][0] = json!(2000);
    let rows: Vec<Value> = rpc(init()
        .into_iter()
        .chain([
            call(3, r),
            call(4, perm),
            call(5, missing_anchor),
            call(6, false_support),
            call(7, foreign),
            call(8, cycle),
            call(9, null),
            call(10, undeclared),
        ])
        .collect())
    .iter()
    .map(|l| serde_json::from_str(l).unwrap())
    .collect();
    let get = |id: u64| &rows.iter().find(|r| r["id"] == id).unwrap()["result"];
    let tool = get(2)["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "tomoai_prepare_component_layout")
        .unwrap();
    assert_eq!(
        tool["inputSchema"]["properties"]["support_graph"]["additionalProperties"],
        false
    );
    assert!(!tool["inputSchema"]["required"]
        .as_array()
        .unwrap()
        .contains(&json!("support_graph")));
    assert_eq!(get(3)["isError"], false);
    assert_eq!(get(3)["structuredContent"], get(4)["structuredContent"]);
    let s = &get(3)["structuredContent"]["declared_support"];
    assert_eq!(s["state"], "declared_nominal_geometry_checked");
    assert_eq!(s["raw_geometry_verified"], false);
    assert_eq!(s["structural_safety_assessed"], false);
    let rel = s["relations"].as_array().unwrap();
    assert_eq!(rel.len(), 4);
    assert!(rel
        .iter()
        .all(|r| r["nominal_area_mm2"] == "120000" && r["nominal_contact_z_mm"] == 100));
    let absent = get(5)["structuredContent"]["message"].as_str().unwrap();
    assert!(absent.contains("missing roots 1 first east.base[0]"));
    assert!(absent.contains("extra anchors 0"));
    let lateral = get(10)["structuredContent"]["message"].as_str().unwrap();
    assert!(lateral.contains("axis x lateral contact unsupported"));
    assert!(lateral.contains("east.base[0]") && lateral.contains("west.base[0]"));
    for (i, code) in [
        (5, "support_anchor"),
        (6, "support_area"),
        (7, "support_edge"),
        (8, "support_cycle"),
        (9, "named support"),
        (10, "support_undeclared_contact"),
    ] {
        assert_eq!(get(i)["isError"], true);
        assert!(
            get(i)["structuredContent"]["message"]
                .as_str()
                .unwrap()
                .starts_with(code),
            "{:?}",
            get(i)
        );
    }
}

#[test]
fn actual_mcp_spatial_scope_checks_group_envelope_and_private_void_ownership() {
    let mut good = request();
    good["spatial_scope"] = json!({"basis":"explicit_concept_assumption","coverage":"whole_nominal_envelope","envelope_mm":rect([0,0,0],[4000,1200,2000]),"exclusive_private_voids":[{"instance":"west","void_index":0},{"instance":"east","void_index":0}],"group_z_spans":[{"key":"reading-deck","z_mm":[0,2000]}]});
    let mut outside = good.clone();
    outside["spatial_scope"]["envelope_mm"]["size_mm"][0] = json!(3900);
    let mut incomplete = good.clone();
    incomplete["spatial_scope"]["envelope_mm"]["size_mm"][0] = json!(4200);
    let mut partial = incomplete.clone();
    partial["spatial_scope"]["coverage"] = json!("partial");
    let mut wrong_group = good.clone();
    wrong_group["spatial_scope"]["group_z_spans"][0]["z_mm"][1] = json!(1999);
    let mut unknown = good.clone();
    unknown["spatial_scope"]["exclusive_private_voids"][0]["void_index"] = json!(1);
    let mut duplicate = good.clone();
    duplicate["spatial_scope"]["exclusive_private_voids"][1] =
        duplicate["spatial_scope"]["exclusive_private_voids"][0].clone();
    let mut null = request();
    null["spatial_scope"] = Value::Null;
    let mut other = request();
    let part = |key: &str, origin| json!({"key":key,"role":"wall","rect":rect(origin,[100,1200,1900]),"repeats":[],"material":"paint","basis":"explicit_concept_assumption","photo_region_note":"Concept enclosure segment"});
    other["prototypes"] = json!([{"key":"left-unit","extent_mm":[2000,1200,2000],"parts":[part("wall",[0,0,100])],"protected_voids":[rect([100,0,100],[1800,1200,1900])]},{"key":"right-unit","extent_mm":[2000,1200,2000],"parts":[part("wall",[1900,0,100])],"protected_voids":[rect([100,0,100],[1800,1200,1900])]}]);
    other["instances"] = json!([{"key":"west","prototype":"left-unit","group":"floor","origin_mm":[0,0,0]},{"key":"east","prototype":"right-unit","group":"floor","origin_mm":[0,0,0]}]);
    other["materials"] = json!([{"key":"paint","rgb":[230,230,227]}]);
    let mut private_conflict = other.clone();
    private_conflict["spatial_scope"] = json!({"basis":"explicit_concept_assumption","coverage":"partial","envelope_mm":rect([0,0,0],[2000,1200,2000]),"exclusive_private_voids":[{"instance":"west","void_index":0},{"instance":"east","void_index":0}],"group_z_spans":[{"key":"floor","z_mm":[0,2000]}]});
    let frames = init()
        .into_iter()
        .chain([
            call(3, good),
            call(4, outside),
            call(5, incomplete),
            call(6, partial),
            call(7, wrong_group),
            call(8, unknown),
            call(9, duplicate),
            call(10, null),
            call(11, other),
            call(12, private_conflict),
        ])
        .collect();
    let raw = rpc(frames);
    let rows = raw
        .iter()
        .map(|r| serde_json::from_str::<Value>(r).unwrap())
        .collect::<Vec<_>>();
    let get = |id: u64| rows.iter().find(|r| r["id"] == id).unwrap();
    for id in [4, 5, 7, 8, 9, 10, 12] {
        assert_eq!(get(id)["result"]["isError"], true, "{}", get(id));
    }
    for id in [3, 6, 11] {
        assert_eq!(get(id)["result"]["isError"], false, "{}", get(id));
    }
    let s = &get(3)["result"]["structuredContent"]["spatial_scope_receipt"];
    assert_eq!(s["all_group_spans_checked"], true);
    assert_eq!(s["all_voids_declared_private"], true);
    assert_eq!(s["private_cross_instance_pairs_checked"], 1);
    assert_eq!(
        s["exclusive_private_voids"],
        json!([{"instance":"east","void_index":0},{"instance":"west","void_index":0}])
    );
    assert_eq!(
        s["group_z_spans"],
        json!([{"key":"reading-deck","z_mm":[0,2000]}])
    );
    assert_eq!(s["survey_verified"], false);
    assert_eq!(s["execution_authorized"], false);
    assert!(get(11)["result"]["structuredContent"]
        .get("spatial_scope_receipt")
        .is_none());
}

#[test]
fn actual_mcp_derives_physical_levels_without_rebinding_blocks() {
    let mut good = request();
    good["spatial_scope"] = json!({"basis":"explicit_concept_assumption","coverage":"whole_nominal_envelope","envelope_mm":rect([0,0,0],[4000,1200,2000]),"exclusive_private_voids":[{"instance":"west","void_index":0},{"instance":"east","void_index":0}],"group_z_spans":[{"key":"reading-deck","z_mm":[0,2000]}],"physical_levels":[0,100,1000,2000]});
    let mut partial = good.clone();
    partial["spatial_scope"]["coverage"] = json!("partial");
    partial["spatial_scope"]["envelope_mm"]["size_mm"][2] = json!(2500);
    partial["spatial_scope"]["physical_levels"] = json!([0, 2000, 2500]);
    let mut legacy = good.clone();
    legacy["spatial_scope"]
        .as_object_mut()
        .unwrap()
        .remove("physical_levels");
    let mut one = good.clone();
    one["instances"].as_array_mut().unwrap().pop();
    one["spatial_scope"]["envelope_mm"]["size_mm"][0] = json!(2000);
    one["spatial_scope"]["exclusive_private_voids"]
        .as_array_mut()
        .unwrap()
        .pop();
    let mut frames = init().to_vec();
    frames.extend([
        call(3, good.clone()),
        call(4, legacy),
        call(5, one),
        call(6, partial),
    ]);
    for (i, z) in [
        json!([0, 1000, 1000, 2000]),
        json!([0, 1500, 1400, 2000]),
        json!([100, 2000]),
        Value::Null,
        json!((0..34).collect::<Vec<_>>()),
    ]
    .into_iter()
    .enumerate()
    {
        let mut bad = good.clone();
        bad["spatial_scope"]["physical_levels"] = z;
        frames.push(call(7 + i as u32, bad));
    }
    let rows = rpc(frames)
        .iter()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .collect::<Vec<_>>();
    let get = |id: u64| &rows.iter().find(|r| r["id"] == id).unwrap()["result"];
    for id in 3..=5 {
        assert_eq!(get(id)["isError"], false, "{}", get(id));
    }
    for id in 6..=11 {
        assert_eq!(get(id)["isError"], true, "{}", get(id));
    }
    let p = &get(3)["structuredContent"];
    let l = &p["spatial_scope_receipt"]["physical_levels"];
    assert_eq!(l["material_counts"], json!([2, 4, 4]));
    assert_eq!(l["protected_void_counts"], json!([0, 2, 2]));
    assert_eq!(l["cross_level_material_count"], 4);
    assert_eq!(l["cross_level_void_count"], 2);
    assert_eq!(l["floor_bottom_boundaries"], json!([[0, 0], [3, 0]]));
    assert_eq!(l["floor_top_boundaries"], json!([[0, 1], [3, 1]]));
    assert_eq!(
        l["single_rect_full_envelope_xy_bottom_boundaries"],
        json!([])
    );
    assert_eq!(l["single_rect_full_envelope_xy_top_boundaries"], json!([]));
    assert!(l["instances"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["levels"] == json!([0, 1, 2])));
    for k in [
        "native_group_rebinding_performed",
        "structural_contact_verified",
        "circulation_verified",
        "survey_verified",
        "execution_authorized",
    ] {
        assert_eq!(l[k], false);
    }
    let q = &get(4)["structuredContent"];
    assert!(q["spatial_scope_receipt"].get("physical_levels").is_none());
    assert_eq!(
        p["document_manifest_template"],
        q["document_manifest_template"]
    );
    assert_eq!(p["world_components"], q["world_components"]);
    assert_eq!(
        get(5)["structuredContent"]["spatial_scope_receipt"]["physical_levels"]
            ["single_rect_full_envelope_xy_top_boundaries"],
        json!([[0, 1]])
    );
}

#[test]
fn actual_compact_family_layout_matches_generic_and_rejects_authority() {
    let compact = json!({"schema":"tomoai.family-layout/1","building_key":"family-test","materials":[{"key":"wall","rgb":[180,170,160]},{"key":"frame","rgb":[70,70,70]},{"key":"glass","rgb":[140,180,200]}],"families":[{"family_id":"fixed_rectangular_window/1","key":"fixed","wall_size_mm":[4000,240,3200],"opening_x_mm":1000,"sill_mm":800,"width_mm":1500,"height_mm":1200,"frame_width_mm":80,"frame_depth_mm":120,"glass_depth_mm":20,"wall_material":"wall","frame_material":"frame","glass_material":"glass","occurrences":[{"key":"first","group":"level-one","origin_mm":[0,0,0]},{"key":"second","group":"level-two","origin_mm":[4500,0,0]}]}]});
    let generic = json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":compact["building_key"],"evidence":{"kind":"explicit_concept"},"materials":compact["materials"],"prototypes":[],"instances":[],"hosted_window_families":compact["families"]});
    let family_call = |id, a| json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"tomoai_prepare_family_layout","arguments":a}});
    let mut forbidden = compact.clone();
    forbidden["execution_authorized"] = json!(true);
    let mut malformed = compact.clone();
    malformed["families"][0]["frame_depth_mm"] = json!("120");
    let rows = rpc(init()
        .into_iter()
        .chain([
            call(3, generic),
            family_call(4, compact),
            family_call(5, forbidden),
            family_call(6, malformed),
        ])
        .collect())
    .iter()
    .map(|s| serde_json::from_str::<Value>(s).unwrap())
    .collect::<Vec<_>>();
    let result = |id| rows.iter().find(|r| r["id"] == id).unwrap()["result"].clone();
    assert_eq!(result(3)["isError"], false);
    assert_eq!(result(4)["isError"], false);
    assert_eq!(
        result(3)["structuredContent"],
        result(4)["structuredContent"]
    );
    assert_eq!(
        result(4)["structuredContent"]["actual_geometry_generated"],
        false
    );
    assert_eq!(
        result(4)["structuredContent"]["fixed_window_families"]["families"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(result(5)["isError"], true);
    assert_eq!(result(6)["isError"], true);
}

#[test]
fn actual_mcp_compact_prototype_variants_match_explicit_independent_blocks() {
    let mut compact = request();
    // The two original walls and slab share roles/materials/notes. Each width
    // variant changes physical dimensions and void explicitly, preserving keys.
    compact["prototype_variants"] = json!([
        {"key":"alcove-wide","base":"alcove","extent_mm":[2500,1200,2000],"part_overrides":[{"key":"base","size_mm":[2500,1200,100]},{"key":"right","origin_mm":[2400,0,100]}],"protected_voids":[rect([100,0,100],[2300,1200,1900])]},
        {"key":"alcove-narrow","base":"alcove","extent_mm":[1500,1200,2000],"part_overrides":[{"key":"base","size_mm":[1500,1200,100]},{"key":"right","origin_mm":[1400,0,100]}],"protected_voids":[rect([100,0,100],[1300,1200,1900])]}
    ]);
    compact["instances"][1]["prototype"] = json!("alcove-wide");
    compact["instances"].as_array_mut().unwrap().push(json!({"key":"north","prototype":"alcove-narrow","group":"upper-deck","origin_mm":[0,0,2500]}));
    let mut explicit = compact.clone();
    explicit
        .as_object_mut()
        .unwrap()
        .remove("prototype_variants");
    for (key, w) in [("alcove-wide", 2500), ("alcove-narrow", 1500)] {
        let mut p = explicit["prototypes"][0].clone();
        p["key"] = json!(key);
        p["extent_mm"] = json!([w, 1200, 2000]);
        p["parts"][0]["rect"]["size_mm"] = json!([w, 1200, 100]);
        p["parts"][2]["rect"]["origin_mm"] = json!([w - 100, 0, 100]);
        p["protected_voids"] = json!([rect([100, 0, 100], [w - 200, 1200, 1900])]);
        explicit["prototypes"].as_array_mut().unwrap().push(p);
    }
    let compact_len = serde_json::to_vec(&compact).unwrap().len();
    let explicit_len = serde_json::to_vec(&explicit).unwrap().len();
    assert!(compact_len < explicit_len);
    let mut bad_base = compact.clone();
    bad_base["prototype_variants"][1]["base"] = json!("alcove-wide");
    let mut wrong_part = compact.clone();
    wrong_part["prototype_variants"][0]["part_overrides"][0]["key"] = json!("invented");
    let mut bad_overlap = compact.clone();
    bad_overlap["prototype_variants"][0]["part_overrides"][1]["origin_mm"] = json!([100, 0, 100]);
    let mut bad_photo = compact.clone();
    bad_photo["evidence"] =
        json!({"kind":"declared_photo","source_id":"fixture","sha256":"a".repeat(64)});
    let rows = rpc(init()
        .into_iter()
        .chain([
            call(3, compact),
            call(4, explicit),
            call(5, bad_base),
            call(6, wrong_part),
            call(7, bad_overlap),
            call(8, bad_photo),
        ])
        .collect())
    .into_iter()
    .map(|r| serde_json::from_str::<Value>(&r).unwrap())
    .collect::<Vec<_>>();
    let get = |id: u64| rows.iter().find(|r| r["id"] == id).unwrap();
    assert_eq!(get(3)["result"]["isError"], false);
    assert_eq!(get(4)["result"]["isError"], false);
    let a = &get(3)["result"]["structuredContent"];
    let b = &get(4)["result"]["structuredContent"];
    assert_eq!(
        serde_json::to_vec(a).unwrap(),
        serde_json::to_vec(b).unwrap()
    );
    assert_eq!(a["world_components"].as_array().unwrap().len(), 9);
    assert_eq!(a["world_protected_voids"].as_array().unwrap().len(), 3);
    assert_eq!(
        a["document_manifest_template"]["prototypes"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    for id in 5..=8 {
        assert_eq!(get(id)["result"]["isError"], true, "negative {id}");
    }
    println!("actual real MCP compact request bytes={compact_len}, explicit={explicit_len}, identical native-plan bytes={} (not measured model tokens)",serde_json::to_vec(a).unwrap().len());
}
