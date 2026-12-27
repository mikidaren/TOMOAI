//! These independently specified geometry cases test exact planning, not a real native run.
use serde_json::{json, Value};
use tomoai_core::{
    component_layout_analytic::{analytic_layout_schema, prepare_analytic_component_layout},
    types::{ErrorCode, Fault},
};

fn rect(o: [i64; 3], s: [i64; 3]) -> Value {
    json!({"kind":"rect_prism","origin_mm":o,"size_mm":s})
}
fn disk(c: [i64; 2], z: i64, h: i64, r: i64) -> Value {
    json!({"kind":"disk_prism","center_mm":c,"base_mm":z,"height_mm":h,"radius_mm":r})
}
fn ring(c: [i64; 2], z: i64, h: i64, inner: i64, outer: i64) -> Value {
    json!({"kind":"ring_prism","center_mm":c,"base_mm":z,"height_mm":h,"inner_radius_mm":inner,"outer_radius_mm":outer})
}
fn part(key: &str, shape: Value) -> Value {
    json!({"key":key,"role":"wall","material":"brick","basis":"explicit_concept_assumption","photo_region_note":"Unit-test geometry, not observed.","shape":shape,"repeats":[]})
}
fn req(parts: Vec<Value>, voids: Vec<Value>) -> Value {
    json!({"schema":"tomoai.component-layout/2","units":"mm","destination":"new_isolated_checkpoint","building_key":"two-forms","evidence":{"kind":"explicit_concept"},"materials":[{"key":"brick","rgb":[1,2,3]}],
        "prototypes":[{"key":"module","local_min_mm":[-1000,-1000,-1000],"extent_mm":[4000,4000,5000],"parts":parts,"protected_voids":voids}],
        "instances":[{"key":"one","prototype":"module","group":"floor","origin_mm":[-1000,2000,1000]}]})
}
fn plan(v: &Value) -> Result<Value, Fault> {
    prepare_analytic_component_layout(v.to_string().as_bytes())
}
fn no_way(v: &Value, substring: &str) {
    let e = plan(v).unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidIntent);
    assert!(e.message.contains(substring), "{}", e.message);
}
fn touches(a: Value, b: Value) {
    assert!(plan(&req(
        vec![part("a", a.clone()), part("b", b.clone())],
        vec![]
    ))
    .is_ok());
    for (solid, void) in [(a.clone(), b.clone()), (b, a)] {
        assert!(plan(&req(vec![part("a", solid)], vec![void])).is_ok());
    }
}
fn penetrates(a: Value, b: Value) {
    for (a, b) in [(a.clone(), b.clone()), (b, a)] {
        no_way(
            &req(vec![part("a", a.clone()), part("b", b.clone())], vec![]),
            "positive volume overlap",
        );
        no_way(
            &req(vec![part("a", a)], vec![b]),
            "protected void intrusion",
        );
    }
}

#[test]
fn circle_pairs_use_strict_squared_external_and_internal_distances() {
    // 300-400-500 diagonal or 299-400 just inside, neither is an AABB test.
    touches(disk([0, 0], 0, 500, 250), disk([300, 400], 0, 500, 250));
    penetrates(disk([0, 0], 0, 500, 250), disk([299, 400], 0, 500, 250));
    // At inner radius 750, a 250 disk centered at distance 500 just fits.
    touches(
        ring([0, 0], 0, 500, 750, 1000),
        disk([300, 400], 0, 500, 250),
    );
    penetrates(
        ring([0, 0], 0, 500, 750, 1000),
        disk([301, 400], 0, 500, 250),
    );
    // The bands share a boundary circle but no interior; then overlap by 1 mm.
    touches(
        ring([0, 0], 0, 500, 250, 500),
        ring([0, 0], 0, 500, 500, 750),
    );
    penetrates(
        ring([0, 0], 0, 500, 250, 500),
        ring([0, 0], 0, 500, 499, 750),
    );
    // The smaller ring hides completely inside the other ring's hole.
    touches(
        ring([0, 0], 0, 500, 750, 1000),
        ring([300, 400], 0, 500, 100, 250),
    );
    penetrates(
        ring([0, 0], 0, 500, 750, 1000),
        ring([301, 400], 0, 500, 100, 250),
    );
}

#[test]
fn rectangle_uses_closest_and_farthest_distance_z_must_overlap() {
    touches(
        disk([0, 0], 0, 500, 500),
        rect([300, 400, 0], [150, 150, 500]),
    );
    penetrates(
        disk([0, 0], 0, 500, 500),
        rect([299, 400, 0], [150, 150, 500]),
    );
    // All rectangle corners are within/across the inner circle, a different extremum.
    touches(
        ring([0, 0], 0, 500, 500, 800),
        rect([0, 0, 0], [300, 400, 500]),
    );
    penetrates(
        ring([0, 0], 0, 500, 500, 800),
        rect([0, 0, 0], [301, 400, 500]),
    );
    touches(
        ring([0, 0], 0, 500, 250, 800),
        rect([300, 300, 500], [150, 150, 500]),
    );
    penetrates(
        ring([0, 0], 0, 500, 250, 800),
        rect([300, 300, 499], [150, 150, 500]),
    );
    touches(
        rect([0, 0, 0], [500, 1000, 500]),
        rect([500, 0, 0], [500, 500, 500]),
    );
    penetrates(
        rect([0, 0, 0], [500, 1000, 500]),
        rect([499, 0, 0], [500, 500, 500]),
    );
}

#[test]
fn staged_analytic_native_inputs_world_shapes_and_groups_are_deterministic() {
    let mut request = req(
        vec![
            part("ann", ring([0, 0], 0, 500, 500, 750)),
            part("disk", disk([0, 0], 0, 500, 250)),
        ],
        vec![ring([0, 0], 0, 500, 250, 500)],
    );
    let mut second = request["prototypes"][0].clone();
    second["key"] = json!("z-peer");
    second["local_min_mm"] = json!([-250, -250, 0]);
    second["extent_mm"] = json!([500, 500, 500]);
    second["parts"] = json!([part("pad", rect([-250, -250, 0], [500, 500, 500]))]);
    second["protected_voids"] = json!([]);
    request["prototypes"].as_array_mut().unwrap().push(second);
    request["instances"]
        .as_array_mut()
        .unwrap()
        .push(json!({"key":"two","prototype":"z-peer","group":"floor","origin_mm":[3000,0,0]}));
    let result = plan(&request).unwrap();
    assert_eq!(
        result["native_bodies"][0]["shape"],
        ring([1000, 1000], 1000, 500, 500, 750)
    );
    assert_eq!(
        result["native_bodies"][1]["shape"],
        disk([1000, 1000], 1000, 500, 250)
    );
    assert_eq!(
        result["native_bodies"][2]["shape"],
        rect([4000, 0, 0], [500, 500, 500])
    );
    assert_eq!(
        result["world_components"][0]["shape"],
        ring([-1000, 2000], 1000, 500, 500, 750)
    );
    assert_eq!(
        result["world_components"][0]["bounds_mm"],
        json!({"min_mm":[-1750,1250,1000],"max_mm":[-250,2750,1500]})
    );
    assert_eq!(
        result["world_protected_voids"][0]["shape"],
        ring([-1000, 2000], 1000, 500, 250, 500)
    );
    assert_eq!(
        result["world_components"][2]["shape"],
        rect([2750, -250, 0], [500, 500, 500])
    );
    let doc = &result["document_manifest_template"];
    assert_eq!(
        doc["prototypes"][0]["instances"][0]["translation_mm"],
        json!([-2000, 1000, 0])
    );
    assert_eq!(
        doc["prototypes"][1]["instances"][0]["translation_mm"],
        json!([-1250, -250, 0])
    );
    assert_eq!(doc["groups"][0]["members"], json!(["one", "two"]));
    assert!(doc["checkpoint_sha256"].is_null());
    for flag in [
        "survey_verified",
        "actual_geometry_generated",
        "execution_authorized",
        "native_document_written",
    ] {
        assert_eq!(result[flag], false);
    }
    request["prototypes"][0]["parts"]
        .as_array_mut()
        .unwrap()
        .reverse();
    request["prototypes"].as_array_mut().unwrap().reverse();
    request["instances"].as_array_mut().unwrap().reverse();
    assert_eq!(plan(&request).unwrap().to_string(), result.to_string());
}

#[test]
fn repeated_radius_bounds_and_world_instance_faults_are_actionable() {
    let mut r = req(vec![part("round", disk([0, 0], 0, 500, 250))], vec![]);
    r["prototypes"][0]["parts"][0]["repeats"] = json!([{"axis":0,"count":2,"pitch_mm":2750}]);
    assert!(plan(&r).is_ok()); // second circle touches x=3000 at its circumference.
    r["prototypes"][0]["parts"][0]["repeats"][0]["pitch_mm"] = json!(2751);
    no_way(&r, "part 'round' repeat 1: axis x actual [2501, 3001]");
    r["prototypes"][0]["parts"][0]["repeats"] = json!([]);
    r["instances"][0]["origin_mm"][0] = json!(999999800);
    no_way(
        &r,
        "instance 'one' prototype 'module' part 'round' repeat 0: axis x actual [999999550, 1000000050]",
    );
}

#[test]
fn invalid_or_unknown_shape_is_not_flattened_or_inferred() {
    let r = req(vec![part("ring", ring([0, 0], 0, 500, 250, 500))], vec![]);
    let proto = &analytic_layout_schema()["properties"]["prototypes"]["items"];
    assert!(proto["properties"]["local_min_mm"].is_object());
    assert!(!proto["required"]
        .as_array()
        .unwrap()
        .contains(&json!("local_min_mm")));
    let mut a = r.clone();
    a["prototypes"][0]["local_min_mm"] = Value::Null;
    no_way(&a, "invalid analytic component layout fields");
    for shape in [
        ring([0, 0], 0, 500, 0, 500),
        ring([0, 0], 0, 500, 500, 500),
        disk([0, 0], 0, 0, 500),
        disk([i64::MIN, 0], 0, 500, 500),
        json!({"kind":"generic_torus"}),
        json!({"kind":"disk_prism","center_mm":[0,0],"base_mm":0,"height_mm":500}),
        json!({"kind":"disk_prism","center_mm":[0.5,0],"base_mm":0,"height_mm":500,"radius_mm":500}),
    ] {
        let mut a = r.clone();
        a["prototypes"][0]["parts"][0]["shape"] = shape;
        assert!(plan(&a).is_err());
    }
    let mut a = r.clone();
    a["schema"] = json!("tomoai.component-layout/1");
    no_way(&a, "unsupported analytic layout schema");
    let mut a = r.clone();
    a["prototypes"][0]["parts"][0]["basis"] = json!("reference_image_estimate");
    no_way(&a, "invalid material, basis");
    let mut raw = r.to_string();
    raw.insert_str(1, "\"units\":\"mm\",");
    assert!(prepare_analytic_component_layout(raw.as_bytes()).is_err());
}

// Two independently placed levels share one editable Block; the clear
// shaft is explicitly world-scoped, while the second post steps towards -Y.
fn local_repair_fixture() -> Value {
    let mut post = part("post", rect([0, -500, 0], [500, 500, 2000]));
    post["repeats"] = json!([{"axis":1,"count":2,"pitch_mm":-1500}]);
    json!({"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":"shared-levels","evidence":{"kind":"explicit_concept"},"materials":[{"key":"brick","rgb":[1,2,3]}],
        "prototypes":[{"key":"level","local_min_mm":[0,-2000,0],"extent_mm":[2000,2000,2000],"parts":[post],"protected_voids":[]}],
        "instances":[{"key":"lower","prototype":"level","group":"floor-0","origin_mm":[1000,1000,0]},{"key":"upper","prototype":"level","group":"floor-1","origin_mm":[1000,1000,2000]}],
        "world_protected_voids":[rect([2000,-500,0],[500,500,4000])]})
}
#[test]
fn local_repeat_and_clear_volume_scope_are_actionable_for_both_layouts() {
    let r = local_repair_fixture();
    let p = plan(&r).unwrap();
    assert_eq!(p["native_bodies"].as_array().unwrap().len(), 2);
    let rows = p["world_components"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    let actual = rows
        .iter()
        .map(|v| v["shape"]["origin_mm"].clone())
        .collect::<Vec<_>>();
    for pos in [
        [1000, 500, 0],
        [1000, -1000, 0],
        [1000, 500, 2000],
        [1000, -1000, 2000],
    ] {
        assert!(actual.contains(&json!(pos)), "{actual:?}");
    }
    assert_eq!(p["world_protected_voids"].as_array().unwrap().len(), 1);
    assert_eq!(p["world_protected_voids"][0]["scope"], "world");
    assert_eq!(
        p["world_protected_voids"][0]["shape"],
        r["world_protected_voids"][0]
    );
    assert!(p["world_protected_voids"][0].get("instance").is_none());
    tomoai_core::analytic_native_runner::preflight_analytic_plan(&p).unwrap();
    let mut wrong = r.clone();
    wrong["prototypes"][0]["protected_voids"] = json!([rect([1000, -1500, 0], [500, 500, 4000])]);
    wrong
        .as_object_mut()
        .unwrap()
        .remove("world_protected_voids");
    let e = plan(&wrong).unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidIntent);
    assert!(
        e.message.contains("prototype 'level' protected void 0")
            && e.message.contains("top-level world_protected_voids")
            && e.message.contains("world=local+instance.origin_mm")
    );
    let mut wrong = r.clone();
    wrong["prototypes"][0]["parts"][0]["repeats"][0]["pitch_mm"] = json!(1500);
    let e = plan(&wrong).unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidIntent);
    assert!(
        e.message.contains("repeat 1: axis y actual [1000, 1500]")
            && e.message.contains("max count 1")
            && e.message.contains("signed pitch 1500")
    );
    let mut wrong = r.clone();
    wrong["world_protected_voids"][0] = rect([1000, 500, 1500], [500, 500, 1000]);
    no_way(&wrong, "protected void intrusion");
    let mut wrong = r.clone();
    wrong["world_protected_voids"] = Value::Null;
    assert!(plan(&wrong).is_err());
    let mut wrong = r.clone();
    wrong["prototypes"][0]["parts"][0]["repeats"][0]["pitch_mm"] = json!(0);
    assert!(plan(&wrong).is_err());
    let schema = analytic_layout_schema();
    assert!(schema["properties"]["world_protected_voids"].is_object());
    assert!(!schema["required"]
        .as_array()
        .unwrap()
        .contains(&json!("world_protected_voids")));
    // Ordinary orthogonal tool has the same signed local part repeat and
    // clear local-vs-world error; no world-scope addition to /1.
    let mut orth = r.clone();
    orth["schema"] = json!("tomoai.component-layout/1");
    orth.as_object_mut()
        .unwrap()
        .remove("world_protected_voids");
    let part = &mut orth["prototypes"][0]["parts"][0];
    let shape = part.as_object_mut().unwrap().remove("shape").unwrap();
    part["rect"] = json!({"origin_mm":shape["origin_mm"],"size_mm":shape["size_mm"]});
    let old = tomoai_core::component_layout::prepare_component_layout(orth.to_string().as_bytes())
        .unwrap();
    assert_eq!(old["world_components"].as_array().unwrap().len(), 4);
    orth["prototypes"][0]["parts"][0]["repeats"][0]["pitch_mm"] = json!(1500);
    let e = tomoai_core::component_layout::prepare_component_layout(orth.to_string().as_bytes())
        .unwrap_err();
    assert!(
        e.message.contains("repeat 1: axis y actual [1000, 1500]")
            && e.message.contains("max count 1")
    );
}

// The following transport/host integration uses a fixture-authored provider decision.
// It does not measure live provider inference or autonomous building reconstruction.
mod transport {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::{
        fs,
        io::{BufRead, BufReader, Write},
        path::PathBuf,
        process::{Child, ChildStdin, ChildStdout, Command, Stdio},
        time::{Instant, SystemTime, UNIX_EPOCH},
    };
    use tomoai_core::{
        agent_loop::{run_loop, End, Journal, LoopHost, PrepareTool},
        types::Result,
    };

    const TOOL: &str = "tomoai_prepare_analytic_component_layout";
    const PROMPT: &str = "给个圆环墙和柱子的试验组合，中间保持透空。";
    const A: &str = "p6-radial-annulus-000-000-000";
    const D: &str = "p6-radial-post-000-000-000";
    const R: &str = "p6-spacer-pier-000-000-000";

    fn mixed(offset: i64) -> Value {
        json!({"schema":"tomoai.component-layout/2","units":"mm","destination":"new_isolated_checkpoint","building_key":"mixed-aperture","evidence":{"kind":"explicit_concept"},"materials":[{"key":"brick","rgb":[1,2,3]}],
        "prototypes":[
            {"key":"radial","local_min_mm":[-2250,-2250,-125],"extent_mm":[4500,4500,3750],"parts":[part("annulus",ring([0,0],250,3000,1500,2000)),part("post",disk([0,0],0,2000,500))],"protected_voids":[ring([0,0],500,1250,750,1250)]},
            {"key":"spacer","local_min_mm":[-250,-500,0],"extent_mm":[1250,1000,1625],"parts":[part("pier",rect([-250,-500,0],[1000,1000,1500]))],"protected_voids":[]}
        ],
        "instances":[
            {"key":"ring-unit","prototype":"radial","group":"annulus-group","origin_mm":[10000,-7500,500]},
            {"key":"pier-unit","prototype":"spacer","group":"spacer-group","origin_mm":[12750+offset,-7500,500]}
        ]})
    }

    fn large_fixture() -> Value {
        let mut prototypes = Vec::new();
        let mut instances = Vec::new();
        for i in 0..3 {
            let key = format!("support-field-{i}");
            let mut p = part("post", rect([0, 0, 0], [500, 500, 1000]));
            p["role"] = json!("pilotis");
            p["repeats"] = json!([{"axis":0,"count":23,"pitch_mm":2000},{"axis":1,"count":16,"pitch_mm":2000}]);
            prototypes.push(
                json!({"key":key,"local_min_mm":[0,0,0],"extent_mm":[45000,31000,1000],"parts":[p],"protected_voids":[]}),
            );
            instances.push(json!({"key":format!("field-{i}"),"prototype":key,"group":format!("level-{i}"),"origin_mm":[i*50000,0,0]}));
        }
        json!({"schema":"tomoai.component-layout/2","units":"mm","destination":"new_isolated_checkpoint","building_key":"support-fields","evidence":{"kind":"explicit_concept"},"materials":[{"key":"brick","rgb":[180,170,160]}],"prototypes":prototypes,"instances":instances})
    }
    #[test]
    #[ignore = "actual pinned native large analytic MCP and two native stages; no model calls"]
    fn actual_large_analytic_layout_over_previous_body_and_command_caps() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let out = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_LARGE_OUTPUT").unwrap());
        let mut h = Harness::new(0);
        h.large = true;
        println!(
            "compiled fixture bytes {}",
            super::plan(&large_fixture())
                .expect("generic large compiler plan")
                .to_string()
                .len()
        );
        let mut j = Journal::default();
        let End::PreparedDraft { receipt_id } = run_loop(
            &mut h,
            "Create an editable building concept model with distributed supports.",
            &[PrepareTool::AnalyticComponentLayout],
            &mut j,
        )
        .unwrap() else {
            panic!("large analytic proposal not prepared: {:?}", j.events)
        };
        let actual = j
            .execute_prepared_isolated(receipt_id, &native, &pin, &out)
            .unwrap();
        assert_eq!(actual["state"], "isolated_native_document_verified");
        assert_eq!(actual["actual_occurrence_bounds_checked"], 1104);
        let stages = actual["geometry"]["native_stage_receipts"]
            .as_array()
            .unwrap();
        assert_eq!(stages.len(), 2);
        assert_eq!(stages[0]["native_command_count"], 1024);
        assert_eq!(stages[1]["native_command_count"], 80);
        assert_eq!(stages[1]["prior_archives_unchanged"], 1024);
        assert_eq!(
            actual["analytic_occurrence_proof"]["positive_material_overlap_count"],
            0
        );
        println!("Actual large analytic product: {}", out.display());
    }
    struct Harness {
        child: Child,
        stdin: ChildStdin,
        stdout: BufReader<ChildStdout>,
        offset: i64,
        profile: bool,
        loft: bool,
        large: bool,
        turns: usize,
        last_receipt: Option<u32>,
    }
    impl Harness {
        fn new(offset: i64) -> Self {
            let mut child = Command::new(env!("CARGO_BIN_EXE_tomoai"))
                .arg("mcp")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let stdin = child.stdin.take().unwrap();
            let stdout = BufReader::new(child.stdout.take().unwrap());
            Self {
                child,
                stdin,
                stdout,
                offset,
                profile: false,
                loft: false,
                large: false,
                turns: 0,
                last_receipt: None,
            }
        }
        fn frame(&mut self, raw: Value) -> Option<Value> {
            let buf = self
                .mcp(raw.to_string().as_bytes(), Instant::now())
                .unwrap()?;
            Some(serde_json::from_slice(&buf).unwrap())
        }
        fn direct(&mut self, id: u32, args: Value) -> Value {
            self.frame(json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":TOOL,"arguments":args}})).unwrap()
        }
    }
    impl Drop for Harness {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
    impl LoopHost for Harness {
        fn mcp(&mut self, frame: &[u8], _: Instant) -> Result<Option<Vec<u8>>> {
            self.stdin.write_all(frame).unwrap();
            self.stdin.write_all(b"\n").unwrap();
            self.stdin.flush().unwrap();
            let req: Value = serde_json::from_slice(frame).unwrap();
            if req.get("id").is_none() {
                return Ok(None);
            }
            let mut line = String::new();
            assert!(self.stdout.read_line(&mut line).unwrap() > 0);
            Ok(Some(line.into_bytes()))
        }
        fn allow_provider_payload(&mut self, _: &[u8]) -> bool {
            true
        }
        fn infer(&mut self, raw: &[u8], _: Instant, _: usize) -> Result<Vec<u8>> {
            let turn: Value = serde_json::from_slice(raw).unwrap();
            assert_eq!(
                turn["original"],
                if self.large {
                    "Create an editable building concept model with distributed supports."
                } else if self.loft {
                    "设计一个可编辑的建筑概念模型，主体为矩形连续收分构件，顶部独立楼板，允许可调概念假设，不是效果图。"
                } else if self.profile {
                    "Make two repeated sloped bracket modules."
                } else {
                    PROMPT
                }
            );
            assert!(turn["offers"]
                .as_array()
                .unwrap()
                .iter()
                .any(|o| o["tool"] == "analytic_component_layout"));
            self.turns += 1;
            let answer = match self.turns {
                1 => {
                    json!({"type":"call","tool":"analytic_component_layout","arguments":if self.large {large_fixture()} else if self.loft {super::loft_fixture()} else if self.profile {super::sloped_fixture()} else {mixed(self.offset)}})
                }
                2 => {
                    let last = turn["observations"].as_array().unwrap().last().unwrap();
                    self.last_receipt = Some(last["receipt_id"].as_u64().unwrap() as u32);
                    if self.offset == 0 {
                        assert_eq!(
                            last["observation"]["state"],
                            "analytic_layout_draft_prepared"
                        );
                        if self.large {
                            assert_eq!(
                                last["observation"]["native_capacity"]["definition_bodies"]["used"],
                                1104
                            );
                            assert_eq!(
                                last["observation"]["native_capacity"]["definition_bodies"]
                                    ["remaining"],
                                944
                            );
                            assert_eq!(
                                last["observation"]["native_capacity"]["seed_stages"],
                                json!([1024, 80])
                            );
                        }
                        if self.profile {
                            assert_eq!(
                                last["observation"]["preliminary_design_review"]
                                    ["placed_member_count"],
                                4
                            );
                            assert_eq!(
                                last["observation"]["preliminary_design_review"]
                                    ["declared_protected_void_count"],
                                2
                            );
                        }
                    } else {
                        assert_eq!(
                            last["observation"]["state"],
                            "layout_valid_but_native_unsupported"
                        );
                        assert_eq!(last["observation"]["native_grid_mm"], 125);
                        assert_eq!(last["observation"]["no_rounding"], true);
                    }
                    // Even the genuine MCP receipt id cannot finish a non-executable plan.
                    json!({"type":"finish","receipt_id":last["receipt_id"]})
                }
                _ => panic!("fixture must not be retried"),
            };
            Ok(serde_json::to_vec(&answer).unwrap())
        }
    }

    #[test]
    fn actual_analytic_mcp_catalog_and_dispatch_mixed_case() {
        let mut h = Harness::new(0);
        assert_eq!(h.frame(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"analytic-aperture","version":"1"}}})).unwrap()["result"]["protocolVersion"],"2025-11-25");
        assert!(h
            .frame(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
            .is_none());
        let catalog = h
            .frame(json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}))
            .unwrap();
        assert!(catalog["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == TOOL));
        let regular = h.direct(3, mixed(0));
        let off_grid = h.direct(4, mixed(1));
        let mut intrusion = mixed(0);
        intrusion["prototypes"][0]["protected_voids"][0]["inner_radius_mm"] = json!(499);
        let refused = h.direct(5, intrusion);
        assert_eq!(regular["result"]["isError"], false);
        assert_eq!(off_grid["result"]["isError"], false);
        let (a, b) = (
            &regular["result"]["structuredContent"],
            &off_grid["result"]["structuredContent"],
        );
        assert_eq!(a["native_bodies"], b["native_bodies"]);
        assert_eq!(
            b["document_manifest_template"]["prototypes"][1]["instances"][0]["translation_mm"],
            json!([8001, -8000, 500])
        );
        assert_eq!(
            a["world_protected_voids"][0]["shape"],
            ring([10000, -7500], 1000, 1250, 750, 1250)
        );
        assert_eq!(a["execution_authorized"], false);
        assert_eq!(refused["result"]["isError"], true);
        assert!(refused["result"]["structuredContent"]["message"]
            .as_str()
            .unwrap()
            .contains("protected void intrusion"));
    }

    #[test]
    fn actual_mcp_corrects_local_array_and_cross_block_clear_volume() {
        let mut h = Harness::new(0);
        h.frame(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"scope-repair","version":"1"}}})).unwrap();
        h.frame(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        let catalog = h
            .frame(json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}))
            .unwrap();
        let schema = &catalog["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["name"] == TOOL)
            .unwrap()["inputSchema"];
        assert!(schema["properties"]["world_protected_voids"].is_object());
        let fixed = local_repair_fixture();
        let mut bad = fixed.clone();
        bad["prototypes"][0]["parts"][0]["repeats"][0]["pitch_mm"] = json!(1500);
        let rejected = h.direct(3, bad);
        assert_eq!(rejected["result"]["isError"], true);
        assert!(rejected["result"]["structuredContent"]["message"]
            .as_str()
            .unwrap()
            .contains("max count 1"));
        let good = h.direct(4, fixed);
        assert_eq!(good["result"]["isError"], false);
        let plan = &good["result"]["structuredContent"];
        assert_eq!(plan["world_protected_voids"][0]["scope"], "world");
        assert_eq!(plan["world_components"].as_array().unwrap().len(), 4);
        assert_eq!(plan["execution_authorized"], false);
    }
    #[test]
    #[ignore = "requires pinned actual native CLI; no provider/model calls"]
    fn actual_native_signed_array_and_world_clear_volume_cold_proof() {
        use tomoai_core::analytic_native_runner::{
            run_analytic_native, verify_analytic_occurrences, AnalyticBody,
        };
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let root = PathBuf::from(std::env::var_os("TOMOAI_SCOPE_REPAIR_PROOF_OUT").unwrap());
        fs::create_dir(&root).unwrap();
        let plan = plan(&local_repair_fixture()).unwrap();
        let bodies: Vec<AnalyticBody> =
            serde_json::from_value(plan["native_bodies"].clone()).unwrap();
        let stage = root.join("stage");
        let graph = root.join("graph");
        let created = run_analytic_native(&bodies, &native, &pin, &stage).unwrap();
        let mut manifest = plan["document_manifest_template"].clone();
        manifest["checkpoint_sha256"] = created["checkpoint_sha256"].clone();
        let mut child = Command::new(env!("CARGO_BIN_EXE_tomoai"))
            .arg("run-reference-document-assembly")
            .arg("--checkpoint")
            .arg(stage.join("master.checkpoint.json"))
            .arg("--native-cli")
            .arg(&native)
            .arg("--native-sha256")
            .arg(&pin)
            .arg("--out")
            .arg(&graph)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(&serde_json::to_vec(&manifest).unwrap())
            .unwrap();
        let result = child.wait_with_output().unwrap();
        assert!(
            result.status.success(),
            "{} {}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );

        let stage_cp = fs::read(stage.join("master.checkpoint.json")).unwrap();
        let graph_cp = fs::read(graph.join("master.checkpoint.json")).unwrap();
        let proof = verify_analytic_occurrences(&graph_cp, &stage_cp, &plan).unwrap();
        assert_eq!(proof["verified_world_component_count"], 4);
        assert_eq!(proof["verified_clear_declared_void_count"], 1);
        assert_eq!(proof["native_graph"]["native_definition_count"], 1);
        assert_eq!(proof["native_graph"]["native_instance_count"], 2);
        let mut forged = plan.clone();
        forged["world_protected_voids"][0]["shape"] = rect([1000, 500, 1500], [500, 500, 1000]);
        assert!(verify_analytic_occurrences(&graph_cp, &stage_cp, &forged).is_err());
        let mut forged = plan.clone();
        forged["world_protected_voids"][0]["instance"] = json!("lower");
        assert!(verify_analytic_occurrences(&graph_cp, &stage_cp, &forged).is_err());
        fs::write(
            root.join("proof.json"),
            serde_json::to_vec_pretty(&proof).unwrap(),
        )
        .unwrap();
        println!(
            "actual native world-protected shaft proof: {}",
            root.display()
        );
    }

    #[test]
    fn off_grid_mcp_observation_cannot_finish_or_create_output() {
        let mut h = Harness::new(1);
        let mut journal = Journal::default();
        let fault = run_loop(
            &mut h,
            PROMPT,
            &[PrepareTool::AnalyticComponentLayout],
            &mut journal,
        )
        .err()
        .expect("the observed MCP receipt must not confer finish authority");
        assert_eq!(fault.code, ErrorCode::InvalidIntent);
        assert!(fault.message.contains("no accepted prepared-draft receipt"));
        assert_eq!(h.turns, 2);
        let id = h.last_receipt.unwrap();
        let layout = journal
            .local_result(id)
            .expect("exact planning receipt is retained");
        assert_eq!(
            layout["document_manifest_template"]["prototypes"][1]["instances"][0]["translation_mm"],
            json!([8001, -8000, 500])
        );
        let grid_fault =
            tomoai_core::analytic_native_runner::preflight_analytic_plan(layout).unwrap_err();
        assert_eq!(grid_fault.code, ErrorCode::Unsupported);
        assert!(grid_fault.message.contains("125 mm grid"));

        let absent = std::env::temp_dir().join(format!(
            "tomoai-p4-refused-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        assert!(!absent.exists());
        let native_unreachable = absent.join("native-must-not-be-invoked");
        let execution = journal
            .execute_prepared_isolated(id, &native_unreachable, &"0".repeat(64), &absent)
            .unwrap_err();
        assert_eq!(execution.code, ErrorCode::WriteNotAuthorized);
        assert!(!absent.exists());
    }

    fn prepare() -> (Journal, u32) {
        let mut h = Harness::new(0);
        let mut journal = Journal::default();
        let End::PreparedDraft { receipt_id } = run_loop(
            &mut h,
            PROMPT,
            &[PrepareTool::AnalyticComponentLayout],
            &mut journal,
        )
        .unwrap() else {
            panic!("fixture did not complete planning")
        };
        assert_eq!(h.turns, 2);
        assert_eq!(journal.provider_attempts, 2); // Simulated calls only.
        assert_eq!(journal.mcp_tool_attempts, 3);
        assert_eq!(
            journal.local_result(receipt_id).unwrap()["actual_geometry_generated"],
            false
        );
        (journal, receipt_id)
    }

    fn read(path: &std::path::Path) -> Value {
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
    }
    fn hash(bytes: &[u8]) -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    #[test]
    #[ignore = "requires pinned external TOMO3D; the provider is simulated, not live"]
    fn fixture_decision_real_mcp_and_native_mixed_aperture_document() {
        let native = PathBuf::from(
            std::env::var_os("TOMOAI_ANALYTIC_NATIVE").expect("absolute pinned TOMO3D path"),
        );
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").expect("explicit TOMO3D SHA256");
        assert_eq!(hash(&fs::read(&native).unwrap()), pin);
        let output = std::env::temp_dir().join(format!(
            "tomoai-p4-mixed-aperture-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let (mut j, id) = prepare();
        let result = j
            .execute_prepared_isolated(id, &native, &pin, &output)
            .unwrap();
        assert_eq!(result["state"], "isolated_native_document_verified");
        assert_eq!(result["binding"]["receipt_id"], id);
        assert_eq!(result["actual_geometry_generated"], true);
        assert_eq!(result["actual_occurrence_bounds_checked"], 3);
        assert_eq!(result["protected_voids_checked"], 1);
        assert_eq!(result["project_write_authorized"], false);
        assert_eq!(result["live_desktop_verified"], false);
        assert_eq!(result["independent_step_readback_measured"], false);

        let stage = output.join("geometry/master.checkpoint.json");
        let graph = output.join("document/master.checkpoint.json");
        assert_eq!(
            hash(&fs::read(&stage).unwrap()),
            result["geometry"]["checkpoint_sha256"]
        );
        assert_eq!(
            hash(&fs::read(&graph).unwrap()),
            result["native_document"]["native_checkpoint_sha256"]
        );
        let source = read(&stage);
        let actual = read(&graph);
        assert_eq!(source["current"].as_array().unwrap().len(), 3);
        assert!(actual["current"].as_array().unwrap().is_empty());
        let raw: std::collections::BTreeMap<String, String> = source["current"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| {
                let s = source["snapshots"][i.as_u64().unwrap() as usize]["archive"]
                    .as_str()
                    .unwrap();
                let v: Value = serde_json::from_str(s).unwrap();
                (v["id"].as_str().unwrap().to_owned(), s.to_owned())
            })
            .collect();
        let doc = &actual["edits"].as_array().unwrap().last().unwrap()["document"];
        for (key, n) in [
            ("definitions", 2),
            ("instances", 2),
            ("groups", 2),
            ("objects", 3),
            ("materials", 1),
        ] {
            assert_eq!(doc[key].as_array().unwrap().len(), n);
        }
        let world = result["analytic_occurrence_proof"]["actual_world_components"]
            .as_array()
            .unwrap();
        let w = |id: &str| world.iter().find(|x| x["definition_body"] == id).unwrap();
        assert_eq!(w(A)["translation_mm"], json!([7750, -9750, 375]));
        assert_eq!(w(R)["translation_mm"], json!([8000, -8000, 500]));
        assert_eq!(w(A)["shape"], ring([10000, -7500], 750, 3000, 1500, 2000));
        assert_eq!(w(D)["shape"], disk([10000, -7500], 500, 2000, 500));
        assert_eq!(w(R)["shape"], rect([12500, -8000, 500], [1000, 1000, 1500]));
        for x in doc["objects"].as_array().unwrap() {
            let id = x["name"].as_str().unwrap();
            assert_eq!(x["geometry"]["entity"]["archive"], raw[id]);
            assert_eq!(x["material_source"], "object");
        }
        let annulus: Value = serde_json::from_str(&raw[A]).unwrap();
        let faces = annulus["faces"].as_array().unwrap();
        assert_eq!(
            faces
                .iter()
                .filter(|f| f["surface"]["kind"] == "plane"
                    && f["inner_loops"].as_array().unwrap().len() == 1)
                .count(),
            2
        );
        assert_eq!(
            faces
                .iter()
                .filter(|f| f["surface"]["kind"] == "extruded_surface")
                .count(),
            4
        );
        let post: Value = serde_json::from_str(&raw[D]).unwrap();
        assert_eq!(
            post["faces"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|f| f["surface"]["kind"] == "cylinder")
                .count(),
            1
        );
        let pier: Value = serde_json::from_str(&raw[R]).unwrap();
        assert!(pier["faces"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["surface"]["kind"] == "plane"));
        assert_eq!(
            result["analytic_occurrence_proof"]["native_occurrence_takeoff_supported"],
            false
        );

        let replay = output.with_extension("replay");
        assert!(j
            .execute_prepared_isolated(id, &native, &pin, &replay)
            .is_err());
        assert!(!replay.exists());
        println!("Native stage and graph witnesses: {}", output.display());
    }
    #[test]
    #[ignore = "requires actual pinned TOMO3D and explicit output; no provider call"]
    fn actual_profile_layout_native_document_and_repeated_block() {
        use std::path::PathBuf;
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let out = PathBuf::from(std::env::var_os("TOMOAI_PROFILE_PROOF_OUT").unwrap());
        let mut h = Harness::new(0);
        h.profile = true;
        let mut journal = Journal::default();
        let End::PreparedDraft { receipt_id } = run_loop(
            &mut h,
            "Make two repeated sloped bracket modules.",
            &[PrepareTool::AnalyticComponentLayout],
            &mut journal,
        )
        .unwrap() else {
            panic!("profile proposal not prepared")
        };
        let actual = journal
            .execute_prepared_isolated(receipt_id, &native, &pin, &out)
            .unwrap();
        assert_eq!(actual["state"], "isolated_native_document_verified");
        assert_eq!(actual["actual_occurrence_bounds_checked"], 4);
        assert_eq!(actual["protected_voids_checked"], 2);
        assert_eq!(
            actual["preliminary_design_review"]["actual_native_occurrence_bounds_checked"],
            4
        );
        assert_eq!(
            actual["preliminary_design_review"]["actual_protected_voids_checked"],
            2
        );
        assert_eq!(
            actual["preliminary_design_review"]["visual_comparison_performed"],
            false
        );
        assert_eq!(
            actual["analytic_occurrence_proof"]["positive_material_overlap_count"],
            0
        );
        assert_eq!(
            actual["analytic_occurrence_proof"]["actual_world_components"]
                .as_array()
                .unwrap()
                .len(),
            4
        );
    }

    #[test]
    #[ignore = "actual pinned native CLI; simulated planning only"]
    fn actual_rectangular_loft_keeps_single_closed_body_and_independent_floor() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let out = PathBuf::from(std::env::var_os("TOMOAI_LOFT_PROOF_OUT").unwrap());
        let mut h = Harness::new(0);
        h.loft = true;
        let mut journal = Journal::default();
        let End::PreparedDraft{receipt_id}=run_loop(&mut h,"设计一个可编辑的建筑概念模型，主体为矩形连续收分构件，顶部独立楼板，允许可调概念假设，不是效果图。",&[PrepareTool::AnalyticComponentLayout],&mut journal).unwrap() else {panic!("loft proposal not prepared")};
        let r = journal
            .execute_prepared_isolated(receipt_id, &native, &pin, &out)
            .unwrap();
        assert_eq!(r["state"], "isolated_native_document_verified");
        assert_eq!(r["actual_occurrence_bounds_checked"], 2);
        assert_eq!(r["protected_voids_checked"], 1);
        assert_eq!(
            r["analytic_occurrence_proof"]["positive_material_overlap_count"],
            0
        );
        let solids = r["geometry"]["actual_solids"].as_array().unwrap();
        let a = solids
            .iter()
            .find(|s| s["shape"]["kind"] == "rectangular_loft")
            .unwrap();
        assert_eq!(a["vertices"], 8);
        assert_eq!(a["edges"], 12);
        assert_eq!(a["faces"], 6);
        assert_eq!(a["volume_m3"]["numerator"], "96000000000");
        assert_eq!(a["volume_m3"]["denominator"], "6000000000");
        assert_eq!(
            r["analytic_occurrence_proof"]["native_graph"]["native_definition_count"],
            2
        );
        assert_eq!(
            r["analytic_occurrence_proof"]["native_graph"]["native_group_count"],
            2
        );
        assert_eq!(
            r["preliminary_design_review"]["distinct_floor_bands_mm"],
            json!([[3000, 3250]])
        );
    }
}

fn bracket(o: [i64; 3], axis: usize, outline: Value, depth: i64) -> Value {
    json!({"kind":"profile_prism","origin_mm":o,"axis":axis,"outline_mm":outline,"depth_mm":depth})
}
fn sloped_fixture() -> Value {
    // The triangular bracket occupies u+v<2000, not its full rectangle.
    // A protected box in the empty corner overlaps its AABB by 500mm per axis.
    let a = bracket([0, 0, 0], 1, json!([[0, 0], [2000, 0], [0, 2000]]), 500);
    let mut r = req(
        vec![part("brace", a)],
        vec![rect([1500, 125, 1500], [500, 250, 500])],
    );
    r["prototypes"][0]["parts"]
        .as_array_mut()
        .unwrap()
        .push(part(
            "taper",
            bracket(
                [2500, 500, 0],
                1,
                json!([[0, 0], [2500, 0], [2500, 250], [0, 500]]),
                500,
            ),
        ));
    r["instances"].as_array_mut().unwrap().push(
        json!({"key":"two","prototype":"module","group":"floor","origin_mm":[3000,2000,1000]}),
    );
    r
}
#[test]
fn convex_profile_material_not_aabb_and_invalid_ring_rejected() {
    let r = sloped_fixture();
    let p = plan(&r).unwrap();
    assert_eq!(p["world_components"].as_array().unwrap().len(), 4);
    assert_eq!(p["world_protected_voids"].as_array().unwrap().len(), 2);
    assert_eq!(p["scope"], "cardinal_profile_analytic_component_concept");
    let mut q = r.clone();
    q["prototypes"][0]["protected_voids"][0] = rect([750, 125, 750], [500, 250, 500]);
    no_way(&q, "protected void intrusion");
    let mut q = r.clone();
    q["prototypes"][0]["parts"][0]["shape"]["outline_mm"] =
        json!([[0, 0], [2000, 0], [1000, 100], [2000, 2000], [0, 2000]]);
    assert!(plan(&q).is_err());
    let mut q = r.clone();
    q["prototypes"][0]["parts"][0]["shape"]["outline_mm"] =
        json!([[0, 0], [2000, 2000], [0, 2000], [2000, 0]]);
    assert!(plan(&q).is_err());
    let mut q = r.clone();
    q["prototypes"][0]["parts"][0]["shape"]["outline_mm"] =
        json!([[0, 0], [2000, 0], [0, 2000], [0, 0]]);
    assert!(plan(&q).is_err());
}

fn loft_shape() -> Value {
    json!({"kind":"rectangular_loft","origin_mm":[0,0,0],"bottom_size_mm":[4000,2000],"top_offset_mm":[1000,250],"top_size_mm":[2000,1500],"height_mm":3000})
}
fn loft_fixture() -> Value {
    let mut deck = part("floor", rect([0, 0, 0], [2000, 1500, 250]));
    deck["role"] = json!("floor");
    json!({"schema":"tomoai.component-layout/2","units":"mm","destination":"new_isolated_checkpoint","building_key":"tapered-section","evidence":{"kind":"explicit_concept"},"materials":[{"key":"brick","rgb":[150,160,180]}],
        "prototypes":[{"key":"taper","extent_mm":[4000,2000,3000],"parts":[part("body",loft_shape())],"protected_voids":[rect([0,0,2500],[500,500,500])]},
        {"key":"deck","extent_mm":[2000,1500,250],"parts":[deck],"protected_voids":[]}],
        "instances":[{"key":"base","prototype":"taper","group":"base-group","origin_mm":[0,0,0]},{"key":"upper","prototype":"deck","group":"floor-group","origin_mm":[1000,250,3000]}]})
}
#[test]
fn rectangular_loft_positive_geometry_not_aabb_and_floor_contact() {
    let r = loft_fixture();
    let p = plan(&r).unwrap();
    assert_eq!(p["world_components"].as_array().unwrap().len(), 2);
    let mut q = r.clone();
    q["prototypes"][0]["protected_voids"][0] = rect([500, 250, 2500], [500, 250, 250]);
    no_way(&q, "protected void intrusion");
    let mut q = r.clone();
    q["instances"][1]["origin_mm"][2] = json!(2999);
    no_way(&q, "positive volume overlap");
    let mut q = r.clone();
    q["prototypes"][0]["parts"][0]["shape"]["top_size_mm"] = json!([0, 1500]);
    assert!(plan(&q).is_err());
}

#[test]
fn rounded_corner_analytic_plan_admits_adjacent_facades_and_separate_floors() {
    let input: Value =
        serde_json::from_str(include_str!("fixtures/rounded-corner-component.json")).unwrap();
    let plan = prepare_analytic_component_layout(&serde_json::to_vec(&input).unwrap()).unwrap();
    assert_eq!(plan["scope"], "rounded_corner_band_component_concept");
    assert_eq!(plan["native_bodies"].as_array().unwrap().len(), 4);
    assert_eq!(plan["world_components"].as_array().unwrap().len(), 5);
    assert_eq!(plan["world_protected_voids"].as_array().unwrap().len(), 1);
    assert_eq!(
        plan["document_manifest_template"]["prototypes"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        plan["footprint_method"],
        "exact_affine_station_and_concentric_radial_separation_for_curved_pairs_and_existing_planar_proofs"
    );
    tomoai_core::analytic_native_runner::preflight_analytic_plan(&plan).unwrap();
    let mut overlap = input.clone();
    overlap["prototypes"][0]["parts"][1]["shape"]["bottom_size_mm"][0] = json!(2250);
    // The new face crosses the quadrant plane: do not infer a curved boolean.
    assert!(
        prepare_analytic_component_layout(&serde_json::to_vec(&overlap).unwrap())
            .unwrap_err()
            .message
            .contains("separating coordinate plane")
    );
    let mut bad = input.clone();
    bad["prototypes"][0]["parts"][0]["shape"]["top_inner_radius_mm"] = json!(875);
    assert!(prepare_analytic_component_layout(&serde_json::to_vec(&bad).unwrap()).is_err());
    let mut void = input.clone();
    void["prototypes"][0]["protected_voids"][0] =
        json!({"kind":"rect_prism","origin_mm":[4000,4000,1000],"size_mm":[500,500,1000]});
    // Even if a particular box might be entirely in the radial hole, first
    // version has no radial/curved proof in overlapping envelopes.
    assert!(
        prepare_analytic_component_layout(&serde_json::to_vec(&void).unwrap())
            .unwrap_err()
            .message
            .contains("separating coordinate plane")
    );
}

#[test]
fn moving_datum_corner_band_uses_exact_affine_separation_not_static_aabb() {
    let input: Value = serde_json::from_str(include_str!(
        "fixtures/rounded-corner-moving-component.json"
    ))
    .unwrap();
    let plan = prepare_analytic_component_layout(&serde_json::to_vec(&input).unwrap()).unwrap();
    assert_eq!(
        plan["footprint_method"],
        "exact_affine_station_and_concentric_radial_separation_for_curved_pairs_and_existing_planar_proofs"
    );
    assert_eq!(plan["native_bodies"].as_array().unwrap().len(), 5);
    assert_eq!(plan["world_components"].as_array().unwrap().len(), 5);
    assert_eq!(plan["world_protected_voids"].as_array().unwrap().len(), 1);
    tomoai_core::analytic_native_runner::preflight_analytic_plan(&plan).unwrap();
    let rows = plan["world_components"].as_array().unwrap();
    let a = &rows
        .iter()
        .find(|v| v["shape"]["kind"] == "rounded_corner_band_loft")
        .unwrap()["bounds_mm"];
    let b = &rows
        .iter()
        .find(|v| v["definition_body"].as_str().unwrap().contains("west-flat"))
        .unwrap()["bounds_mm"];
    assert!(a["min_mm"][0].as_i64().unwrap() < b["max_mm"][0].as_i64().unwrap());
    assert!(a["min_mm"][1].as_i64().unwrap() < b["max_mm"][1].as_i64().unwrap());
    let mut bad = input.clone();
    bad["prototypes"][0]["parts"][1]["shape"]["top_size_mm"][0] = json!(1125); // crosses moving center plane at top
    assert!(
        prepare_analytic_component_layout(&serde_json::to_vec(&bad).unwrap())
            .unwrap_err()
            .message
            .contains("separating coordinate plane")
    );
    let mut bad = input.clone();
    bad["prototypes"][0]["parts"][0]["shape"]["scale_datum_mm"] = json!([1, 0]); // top center fractional mm
    assert!(
        prepare_analytic_component_layout(&serde_json::to_vec(&bad).unwrap())
            .unwrap_err()
            .message
            .contains("fractional mm")
    );
    let mut bad = input.clone();
    bad["prototypes"][0]["protected_voids"][0]["top_size_mm"] = json!([1625, 1625]); // intersects moving band's envelope; no false void claim
    assert!(prepare_analytic_component_layout(&serde_json::to_vec(&bad).unwrap()).is_err());
}

#[test]
fn fixed_corner_taper_and_concentric_radial_pairs_are_exactly_classified() {
    let band = |inner, outer, ti, to, q| json!({"kind":"rounded_corner_band_loft","center_mm":[0,0],"base_mm":0,"height_mm":2000,"inner_radius_mm":inner,"outer_radius_mm":outer,"top_inner_radius_mm":ti,"top_outer_radius_mm":to,"quadrant":q});
    let outer = band(1500, 2000, 750, 1000, 0);
    let flat = json!({"kind":"rectangular_loft","origin_mm":[2000,0,0],"bottom_size_mm":[500,500],"top_offset_mm":[-1000,0],"top_size_mm":[500,500],"height_mm":2000});
    touches(outer.clone(), flat.clone()); // static XY envelopes overlap; every station separated.
    let mut crossed = flat.clone();
    crossed["top_offset_mm"][0] = json!(-1125);
    let fault = plan(&req(
        vec![part("curved", outer.clone()), part("flat", crossed)],
        vec![],
    ))
    .unwrap_err();
    assert_eq!(fault.code, ErrorCode::Unsupported);
    assert!(
        fault.message.contains("curved")
            && fault.message.contains("flat")
            && fault.message.contains("radii [1500,2000]->[750,1000]")
            && fault.message.contains("endpoint_xy=")
    );
    touches(outer.clone(), band(1250, 1500, 625, 750, 0)); // identical radial boundary both stations.
    let mut east = outer.clone();
    east["center_mm"] = json!([1000, 0]);
    let mut west = band(1500, 2000, 750, 1000, 1);
    west["center_mm"] = json!([1000, 0]);
    touches(east, west); // adjacent quadrant, no positive material intersection.
    no_way(
        &req(
            vec![
                part("outer", outer.clone()),
                part("inner", band(1250, 1750, 625, 875, 0)),
            ],
            vec![],
        ),
        "positive volume overlap",
    );
    // Two radial intervals touch at bottom, overlap at upper interior as the inner band grows.
    no_way(
        &req(
            vec![
                part("outer", outer.clone()),
                part("inner", band(1000, 1500, 750, 1125, 0)),
            ],
            vec![],
        ),
        "positive volume overlap",
    );
    let bad = band(1500, 2000, 1200, 1600, 0);
    let e = plan(&req(vec![part("fixed-scale", bad)], vec![])).unwrap_err();
    assert_eq!(e.code, ErrorCode::Unsupported);
    assert!(
        e.message.contains("fixed-scale")
            && e.message.contains("bottom [1500,2000] top [1200,1600]")
    );
}

#[test]
#[ignore = "actual pinned native concentric rounded bands and affine station neighbors"]
fn actual_native_disjoint_rounded_station_assembly() {
    use std::{fs, path::PathBuf};
    use tomoai_core::{
        analytic_native_runner::{run_analytic_native, verify_analytic_occurrences, AnalyticBody},
        reference_document_assembly::run as run_document_assembly,
    };
    let binary = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
    let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
    let root = PathBuf::from(std::env::var_os("TOMOAI_CURVED_PROOF_OUT").unwrap());
    fs::create_dir(&root).unwrap();
    let band = |i, o, ti, to| json!({"kind":"rounded_corner_band_loft","center_mm":[0,0],"base_mm":0,"height_mm":2000,"inner_radius_mm":i,"outer_radius_mm":o,"top_inner_radius_mm":ti,"top_outer_radius_mm":to,"quadrant":0});
    let outer = band(1500, 2000, 750, 1000);
    let inner = band(1250, 1500, 625, 750);
    let neighbor = json!({"kind":"rectangular_loft","origin_mm":[2000,0,0],"bottom_size_mm":[500,500],"top_offset_mm":[-1000,0],"top_size_mm":[500,500],"height_mm":2000});
    let plan = plan(&req(
        vec![
            part("outer", outer),
            part("inner", inner),
            part("neighbor", neighbor),
        ],
        vec![],
    ))
    .unwrap();
    let bodies: Vec<AnalyticBody> = serde_json::from_value(plan["native_bodies"].clone()).unwrap();
    tomoai_core::analytic_native_runner::preflight_analytic_plan(&plan).unwrap();
    let stage = root.join("stage");
    let doc = root.join("document");
    let created = run_analytic_native(&bodies, &binary, &pin, &stage).unwrap();
    let mut manifest = plan["document_manifest_template"].clone();
    manifest["checkpoint_sha256"] = created["checkpoint_sha256"].clone();
    run_document_assembly(
        &serde_json::to_vec(&manifest).unwrap(),
        &stage.join("master.checkpoint.json"),
        &binary,
        &pin,
        &doc,
    )
    .unwrap();
    let proof = verify_analytic_occurrences(
        &fs::read(doc.join("master.checkpoint.json")).unwrap(),
        &fs::read(stage.join("master.checkpoint.json")).unwrap(),
        &plan,
    )
    .unwrap();
    assert_eq!(proof["verified_world_component_count"], 3);
    assert_eq!(proof["positive_material_overlap_count"], 0);
    assert_eq!(proof["native_graph"]["native_definition_count"], 1);
    assert_eq!(proof["native_graph"]["native_instance_count"], 1);
    fs::write(
        root.join("verification.json"),
        serde_json::to_vec_pretty(&proof).unwrap(),
    )
    .unwrap();
}
