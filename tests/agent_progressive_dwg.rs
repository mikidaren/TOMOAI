//! Real local HTTP/MCP/native product fixture. Source observations are actual;
//! fixture decisions and floor dimensions are synthetic, not source interpretation.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};
use tomoai_core::{
    agent_provider::compatible::CompatibleProvider,
    desktop_agent_embedded::{
        DesktopAgentMode, DesktopAgentOptions, DesktopAttachment, DesktopAttachmentKind,
        DesktopDwgReferenceOptions, DesktopEmbeddedConfig, DesktopProfessionalOptions,
        EmbeddedDesktopAgentRun,
    },
    desktop_agent_run::DesktopAgentGrant,
};
fn hash(p: &Path) -> String {
    Sha256::digest(fs::read(p).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn request(socket: &TcpStream) -> Value {
    socket
        .set_read_timeout(Some(Duration::from_secs(120)))
        .unwrap();
    let mut r = BufReader::new(socket.try_clone().unwrap());
    let mut len = None;
    loop {
        let mut line = String::new();
        r.read_line(&mut line).unwrap();
        if line == "\r\n" {
            break;
        }
        if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            len = Some(v.trim().parse::<usize>().unwrap());
        }
    }
    let mut raw = vec![0; len.unwrap()];
    r.read_exact(&mut raw).unwrap();
    serde_json::from_slice(&raw).unwrap()
}
fn frame(req: &Value) -> Value {
    if let Some(text) = req["messages"][1]["content"].as_str() {
        return serde_json::from_str(text).unwrap();
    }
    let content = req["messages"][1]["content"].as_array().unwrap();
    serde_json::from_str(
        content
            .iter()
            .find_map(|x| x["text"].as_str().filter(|s| s.starts_with('{')))
            .unwrap(),
    )
    .unwrap()
}
fn images(req: &Value) -> usize {
    req["messages"][1]["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|x| {
            x["image_url"]["url"]
                .as_str()
                .is_some_and(|v| v.starts_with("data:image/png;base64,"))
        })
        .count()
}
fn respond(mut socket: TcpStream, v: Value, model: &str) {
    let c = json!({"object":"chat.completion.chunk","id":"progressive-fixture","model":model,"choices":[{"index":0,"delta":{"content":v.to_string()},"finish_reason":"stop"}]});
    let u = json!({"object":"chat.completion.chunk","id":"progressive-fixture","model":model,"choices":[],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}});
    let body = format!("data: {c}\n\ndata: {u}\n\ndata: [DONE]\n\n");
    write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\n{}",body.len(),body).unwrap();
}
fn layout(group: &str, z: i64) -> Value {
    let part = |key: &str, role: &str, o: [i64; 3], s: [i64; 3]| json!({"key":key,"role":role,"material":"white","rect":{"origin_mm":o,"size_mm":s},"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Synthetic nominal repeated floor geometry, not surveyed"});
    let proto = format!("{group}-bay");
    json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":format!("public-{group}"),"evidence":{"kind":"explicit_concept"},"materials":[{"key":"white","rgb":[220,220,220]}],"prototypes":[{"key":proto,"extent_mm":[2000,1200,3000],"parts":[part("slab","floor",[0,0,0],[2000,1200,100]),part("left","wall",[0,0,100],[100,1200,2900]),part("right","wall",[1900,0,100],[100,1200,2900])],"protected_voids":[{"origin_mm":[100,0,100],"size_mm":[1800,1200,2900]}]}],"instances":[{"key":format!("{group}-west"),"prototype":proto,"group":group,"origin_mm":[0,0,z]},{"key":format!("{group}-east"),"prototype":proto,"group":group,"origin_mm":[2000,0,z]}]})
}
fn read(p: &Path) -> Value {
    serde_json::from_slice(&fs::read(p).unwrap()).unwrap()
}
#[test]
#[ignore = "actual pinned DWG/native append/curl and local role protocol only"]
fn actual_literal_dwg_two_floor_professional() {
    run_fixture(
        false, false, false, false, false, false, false, false, false,
    );
}
#[test]
#[ignore = "actual pinned DWG/native append/curl plus real scoped floor Agent and independent rereview"]
fn actual_shared_floor_supervisor_scoped_revision() {
    run_fixture(true, false, false, false, false, false, false, false, false);
}
#[test]
#[ignore = "actual native cross-floor conflict and grouped correction"]
fn actual_cross_floor_conflict_local_recovery() {
    run_fixture(false, true, false, false, false, false, false, false, false);
}
#[test]
#[ignore = "actual two native floor groups with a continuous stair plate and ordinary walls, local roles only"]
fn actual_professional_continuous_stair_and_floor() {
    run_fixture(false, false, true, false, false, false, false, false, false);
}
fn analytic_lower(group: &str) -> Value {
    let part = |key: &str, role: &str, origin: [i64; 3], outline: Value, depth: i64| json!({"key":key,"role":role,"material":"white","basis":"explicit_concept_assumption","photo_region_note":"Adjustable synthetic mixed assembly","shape":{"kind":"simple_profile_prism","axis":2,"outline_mm":outline,"origin_mm":origin,"depth_mm":depth},"repeats":[]});
    json!({"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":"stair-lower","evidence":{"kind":"explicit_concept"},"materials":[{"key":"white","rgb":[220,220,220]}],"prototypes":[{"key":"upper-deck","local_min_mm":[0,0,0],"extent_mm":[4000,6000,3000],"parts":[part("arrival","floor",[0,4800,2750],json!([[0,0],[4000,0],[4000,1200],[0,1200]]),250),part("wall","wall",[1500,0,0],json!([[0,0],[250,0],[250,1000],[0,1000]]),2750)],"protected_voids":[]}],"instances":[{"key":"arrival-and-wall","prototype":"upper-deck","group":group,"origin_mm":[0,0,0]}],"stair_plate_families":[{"family_id":"continuous_stair_plate/1","key":"stair-plate","total_rise_mm":3000,"riser_counts":[6,6],"intermediate_rise_mm":0,"tread_depths_mm":[300,300],"clear_width_mm":1200,"platform_length_mm":1200,"slab_vertical_thickness_mm":180,"finish_thickness_mm":20,"structure_material":"white","finish_material":"white","direction":"positive_y","source_basis_note":"Synthetic stair to adjacent upper deck at shared datum, not surveyed","occurrences":[{"key":"stair-flight","group":group,"origin_mm":[0,0,0]}]}]})
}
#[test]
#[ignore = "actual previous accepted floor, independent supervisor and typed native stair family regeneration"]
fn actual_professional_stair_family_auto_revision() {
    run_fixture(false, false, false, true, false, false, false, false, false);
}
#[test]
#[ignore = "actual two-floor native supervisor rejection and correction, loopback only"]
fn actual_grouped_supervisor_rejection_recovery() {
    run_fixture(false, false, false, false, true, false, false, false, false);
}
#[test]
#[ignore = "actual two-floor native closed wall corner normalization and repeated Block"]
fn actual_wall_endpoint_junction_native_floor_reuse() {
    run_fixture(false, false, false, false, false, true, false, false, false);
}
#[test]
#[ignore = "actual room semantics to native walls and same-history typed room parameter edit"]
fn actual_room_enclosure_parameters_professional() {
    run_fixture(false, false, false, false, false, false, true, false, false);
}
#[test]
#[ignore = "actual clean accepted floor pause and cold continued native Professional task"]
fn actual_professional_floor_pause_and_continue() {
    run_fixture(false, false, false, false, false, false, false, true, false);
}
#[test]
#[ignore = "actual failed unbuilt floor with known valid provider responses, cold continuation"]
fn actual_professional_known_unbuilt_floor_recovery() {
    run_fixture(false, false, false, false, false, false, false, false, true);
}
fn hash_tree(root: &Path) -> std::collections::BTreeMap<String, String> {
    fn walk(root: &Path, dir: &Path, out: &mut std::collections::BTreeMap<String, String>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(root, &p, out);
            } else {
                out.insert(
                    p.strip_prefix(root).unwrap().to_string_lossy().into_owned(),
                    hash(&p),
                );
            }
        }
    }
    let mut out = std::collections::BTreeMap::new();
    walk(root, root, &mut out);
    out
}
#[test]
#[ignore = "actual public CLI desktop-equivalent paused floor and cold headless continuation"]
fn actual_headless_professional_dwg_pause_and_continue() {
    run_fixture_with_route(
        false, false, false, false, false, false, false, true, false, true,
    );
}
#[test]
#[ignore = "actual two distinct generic DWG sources through headless Professional batch, local roles only"]
fn actual_headless_professional_dwg_batch() {
    let prompt = "帮我建模";
    run_headless_professional_dwg_batch([prompt, prompt]);
}
#[test]
#[ignore = "actual English building and construction goals on two pinned generic native drawings"]
fn actual_headless_professional_dwg_batch_english() {
    run_headless_professional_dwg_batch([
        "Build a conceptual editable two-storey structure from this synthetic local drawing.",
        "Construct an editable building from this DWG.",
    ]);
}
fn run_headless_professional_dwg_batch(prompts: [&'static str; 2]) {
    let root = PathBuf::from(std::env::var_os("TOMOAI_PROGRESSIVE_DWG_PROOF").unwrap());
    fs::create_dir(&root).unwrap();
    let native = PathBuf::from(std::env::var_os("TOMOAI_FLOOR_TEST_NATIVE").unwrap());
    let native_sha = std::env::var("TOMOAI_FLOOR_TEST_NATIVE_SHA").unwrap();
    let curl = PathBuf::from(std::env::var_os("TOMOAI_COMPAT_CURL").unwrap());
    let curl_sha = std::env::var("TOMOAI_COMPAT_CURL_SHA").unwrap();
    let sources = [
        PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_SYNTHETIC_DWG").unwrap()),
        PathBuf::from(std::env::var_os("TOMOAI_BATCH_SECOND_GENERIC_DWG").unwrap()),
    ];
    let pins = [hash(&sources[0]), hash(&sources[1])];
    assert_ne!(pins[0], pins[1]);
    let mut cases = Vec::new();
    let mut threads = Vec::new();
    for (index, drawing) in sources.iter().enumerate() {
        let prompt = prompts[index];
        let source_pin = pins[index].clone();
        let builder = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let builder_port = builder.local_addr().unwrap().port();
        let supervisor = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let supervisor_port = supervisor.local_addr().unwrap().port();
        threads.push(thread::spawn(move || {
            for turn in 0..3 {
                let (socket, _) = builder.accept().unwrap();
                let req = request(&socket);
                assert!(images(&req) > 0);
                let f = frame(&req);
                assert_eq!(f["cad_drawing"]["source_sha256"], source_pin);
                assert_eq!(f["original"], prompt);
                let decision = if turn == 0 {
                    let levels = [("ground",0,"floor-a"),("upper",3000,"floor-b")].iter()
                        .map(|(id,z,group)| json!({"level_id":id,"elevation_mm":z,"elevation_basis":"adjustable_assumption",
                            "plan_reference":{"kind":"initial_image","image_index":1},"group":group,
                            "registration":{"anchor_id":"nominal-datum","world_anchor_xy_mm":[0,0],"basis":"adjustable_assumption"}}))
                        .collect::<Vec<_>>();
                    json!({"type":"level_schedule","subject":"building","subject_references":[{"kind":"initial_image","image_index":1}],"levels":levels})
                } else {
                    let group = if turn == 1 {"floor-a"} else {"floor-b"};
                    assert_eq!(f["floor_stage_context"]["group"], group);
                    json!({"type":"call","tool":"component_layout","arguments":layout(group,0),"finish_if_prepared":true})
                };
                respond(socket,decision,"batch-builder");
            }
        }));
        threads.push(thread::spawn(move || {
            for i in 0..2 {
                let (socket, _) = supervisor.accept().unwrap();
                let req = request(&socket);
                assert!(images(&req)>=2);
                let f = frame(&req);
                assert_eq!(f["original_task"],prompt);
                assert_eq!(f["current_document_summary"]["occurrence_count"],(i+1)*6);
                respond(socket,json!({"decision":"accept","deviations":[],"local_corrections":[],"user_question":null}),"batch-supervisor");
            }
        }));
        let req = json!({
            "source":{"path":drawing,"sha256":pins[index]},
            "native":{"path":native,"sha256":native_sha},"curl":{"path":curl,"sha256":curl_sha},
            "builder":{"provider":"local","model":"batch-builder","local_port":builder_port},
            "supervisor":{"provider":"local","model":"batch-supervisor","local_port":supervisor_port},
            "output_root":root.join(format!("case-{index}")),"prompt":prompt,"explicit_units":"mm",
            "max_rounds":12,"total_token_budget":100000,"time_budget_seconds":1080,"max_output_tokens":4000,
            "grants":{"public_text":true,"isolated_draft":true,"preview":true,"derived_text":true,"image_vision":true,"supervisor_review":true}
        });
        if index == 1 {
            let mut refused = req.clone();
            refused["output_root"] = json!(root.join("refused"));
            refused["grants"]["public_text"] = json!(false);
            cases.push(json!({"id":"refused","action":"start","request":refused}));
        }
        cases.push(json!({"id":format!("case-{index}"),"action":"start","request":req}));
    }
    let request = json!({"ledger_root":root.join("ledger"),"cases":cases});
    let first = headless_cmd("batch", &request).unwrap();
    let rows = first["cases"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[1]["state"], "error");
    assert!(!root.join("refused").exists());
    for row in [&rows[0], &rows[2]] {
        assert_eq!(
            row["product_status"]["state"], "isolated_native_draft_verified",
            "{row}"
        );
        assert_eq!(row["product_status"]["reported_tokens"], 650);
        assert_eq!(row["product_status"]["occurrence_count"], 12);
        assert_eq!(row["reused"], false);
    }
    let before = hash_tree(&root);
    for t in threads {
        t.join().unwrap();
    }
    let repeated = headless_cmd("batch", &request).unwrap();
    assert_eq!(repeated["cases"].as_array().unwrap().len(), 3);
    assert!(repeated["cases"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["reused"] == true));
    assert_eq!(before, hash_tree(&root));
    assert_eq!([hash(&sources[0]), hash(&sources[1])], pins);
    fs::write(
        root.join("batch-proof.json"),
        serde_json::to_vec_pretty(&first).unwrap(),
    )
    .unwrap();
}
fn headless_cmd(action: &str, value: &Value) -> std::result::Result<Value, Value> {
    use std::process::{Command, Stdio};
    let mut child = Command::new(env!("CARGO_BIN_EXE_tomoai"))
        .args(["agent-professional-dwg", action])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(value).unwrap())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let result: Value = serde_json::from_slice(&out.stdout).expect("headless terminal JSON");
    if out.status.success() {
        Ok(result)
    } else {
        Err(result)
    }
}
fn run_fixture(
    revise_upper: bool,
    recover_cross: bool,
    stair_lower: bool,
    stair_revision: bool,
    recover_grouped: bool,
    wall_corner: bool,
    room_family: bool,
    continue_floor: bool,
    known_floor: bool,
) {
    run_fixture_with_route(
        revise_upper,
        recover_cross,
        stair_lower,
        stair_revision,
        recover_grouped,
        wall_corner,
        room_family,
        continue_floor,
        known_floor,
        false,
    )
}
fn run_fixture_with_route(
    revise_upper: bool,
    recover_cross: bool,
    stair_lower: bool,
    stair_revision: bool,
    recover_grouped: bool,
    wall_corner: bool,
    room_family: bool,
    continue_floor: bool,
    known_floor: bool,
    headless: bool,
) {
    let root = PathBuf::from(std::env::var_os("TOMOAI_PROGRESSIVE_DWG_PROOF").unwrap());
    fs::create_dir(&root).unwrap();
    let native = PathBuf::from(std::env::var_os("TOMOAI_FLOOR_TEST_NATIVE").unwrap());
    let native_sha = std::env::var("TOMOAI_FLOOR_TEST_NATIVE_SHA").unwrap();
    let drawing = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_SYNTHETIC_DWG").unwrap());
    let drawing_sha = hash(&drawing);
    let curl = PathBuf::from(std::env::var_os("TOMOAI_COMPAT_CURL").unwrap());
    let curl_sha = std::env::var("TOMOAI_COMPAT_CURL_SHA").unwrap();
    let builder = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let builder_port = builder.local_addr().unwrap().port();
    let supervisor = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let supervisor_port = supervisor.local_addr().unwrap().port();
    let user = "帮我建模";
    let source_pin = drawing_sha.clone();
    let build_thread = thread::spawn(move || {
        for wire_turn in 0..(7
            + usize::from(revise_upper)
            + usize::from(recover_cross)
            + usize::from(stair_revision)
            + 2 * usize::from(recover_grouped)
            + usize::from(room_family)
            + 3 * usize::from(known_floor))
        {
            let mut turn = if wire_turn > 2 {
                wire_turn - 1
            } else {
                wire_turn
            };
            let (socket, _) = builder.accept().unwrap();
            let req = request(&socket);
            let f = frame(&req);
            let resumed = known_floor && turn >= 7;
            if known_floor && turn == 6 {
                assert!(f["observations"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v["message"]
                        .as_str()
                        .is_some_and(|s| s.contains("positive volume overlap"))));
                respond(
                    socket,
                    json!({"type":"stop","reason":"need_user_choice"}),
                    "builder-fixture",
                );
                continue;
            }
            if resumed {
                assert_eq!(
                    f["floor_stage_context"]["known_previous_geometry_rejection"]
                        ["known_local_geometry_rejection"],
                    true
                );
                assert!(
                    f["floor_stage_context"]["known_previous_geometry_rejection"]["message"]
                        .as_str()
                        .unwrap()
                        .contains("positive volume overlap")
                );
                turn = if turn == 7 { 4 } else { 5 };
            }

            if wire_turn == 2 {
                let b: [f64; 4] =
                    serde_json::from_value(f["cad_drawing"]["presentation_bounds_xy"].clone())
                        .unwrap();
                let roi = [b[0], b[1], (b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
                respond(
                    socket,
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"visual","region_xy":roi}}),
                    "builder-fixture",
                );
                continue;
            }
            if room_family && turn == 6 {
                let offered = f["room_parameter_controls"]
                    .as_array()
                    .expect("room parameter controls on real local frame");
                assert_eq!(offered.len(), 1);
                assert_eq!(
                    offered[0]["space_annotation"]["occupancy_is_semantic_only"],
                    true
                );
                respond(
                    socket,
                    json!({"type":"revise_room_parameters","prototype":"room-bay","changes":{"thickness_mm":150,"entry_width_mm":1000}}),
                    "builder-fixture",
                );
                continue;
            }
            if recover_grouped && turn >= 6 {
                let original = f["original"].as_str().unwrap();
                if turn == 7 {
                    assert!(original.contains("Native local revision refused before editing"));
                    assert!(original.contains("added_protected_void_intrusion"));
                }
                let width = if turn == 6 { 200 } else { 75 };
                respond(
                    socket,
                    json!({"type":"revise_grouped_members","targets":[{"prototype":"floor-b-bay","part":"left","repeat_indices":[0],"replacements":[{"key":"left-local","origin_mm":[0,0,0],"size_mm":[width,1200,2900]}]}]}),
                    "builder-fixture",
                );
                continue;
            }
            if turn == 6 && stair_revision {
                assert_eq!(f["schema"], "tomoai.stair-family-revision-turn/1");
                assert!(f["original"].as_str().unwrap().contains("width"));
                assert_eq!(f["current_controls"][0]["prototype"], "stair-plate");
                respond(
                    socket,
                    json!({"type":"regenerate_stair_family","prototype":"stair-plate","changes":{"riser_counts":[5,6],"tread_depths_mm":[360,300],"clear_width_mm":1000}}),
                    "builder-fixture",
                );
                continue;
            }
            if turn == 6 && recover_cross {
                assert!(f["original"]
                    .as_str()
                    .unwrap()
                    .contains("Native cross-floor check"));
                respond(
                    socket,
                    json!({"type":"revise_grouped_members","targets":[{"prototype":"floor-b-bay","part":"slab","repeat_indices":[0],"replacements":[{"key":"slab-local","origin_mm":[100,0,0],"size_mm":[1800,1200,100]}]}]}),
                    "builder-fixture",
                );
                continue;
            }
            if turn == 6 {
                assert_eq!(f["schema"], "tomoai.scoped-box-agent-turn/1");
                assert!(f["original"].as_str().unwrap().contains(user));
                assert!(f["original"].as_str().unwrap().contains("75 mm"));
                assert_eq!(images(&req), 0);
                assert_eq!(f["current_controls"]["scope"], "this_floor_instances");
                assert_eq!(f["current_controls"]["affected_instance_count"], 2);
                let left = f["current_controls"]["members"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|r| r["name"].as_str().unwrap().contains("-left-"))
                    .unwrap();
                assert_eq!(left["size_mm"][0], 100);
                let tool = &f["offers"][0]["tool"];
                assert_eq!(tool, "tomoai_prepare_scoped_box_reduction");
                respond(
                    socket,
                    json!({"type":"call","tool":tool,"arguments":{"member_index":left["member_index"],"axis":0,"new_size_mm":75}}),
                    "builder-fixture",
                );
                continue;
            }
            assert_eq!(f["original"], user);
            if turn == 3 {
                assert_eq!(f["schema"], "tomoai.floor-registration-revision-turn/1");
                assert_eq!(f["level_id"], "upper");
                assert_eq!(f["source_sha256"], source_pin);
                assert_eq!(f["original_rotation_degrees"], 0.0);
                assert_eq!(f["nominal_direction_conflict"], 180.0);
                assert_eq!(f["world_anchor_xy_mm"], json!([3125, -250]));
                assert_eq!(images(&req), 0);
                respond(
                    socket,
                    json!({"type":"floor_registration_revision","level_id":"upper","rotation_degrees":180}),
                    "builder-fixture",
                );
                continue;
            }
            assert!(images(&req) > 0);
            assert!(f["cad_drawing"]["reference_set"]["manifest_sha256"]
                .as_str()
                .is_some_and(|s| s.len() == 64));
            assert_eq!(f["cad_drawing"]["source_sha256"], source_pin);
            let decision = match turn {
                0 => {
                    assert!(f["offers"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .all(|o| o["tool"] == "cad_region"));
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"geometry","region_xy":f["cad_drawing"]["presentation_bounds_xy"],"limit":8}})
                }
                1 => {
                    let observed = f["observations"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|o| {
                            o["status"] == "cad_region_observed"
                                && o["result"]["kind"] == "geometry"
                        })
                        .unwrap();
                    let (idx, line) = observed["result"]["rows"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .enumerate()
                        .find(|(_, r)| r["row"]["curve"]["kind"] == "line")
                        .unwrap();
                    let start = &line["row"]["curve"]["start"];
                    let end = &line["row"]["curve"]["end"];
                    let direction = [
                        end[0].as_f64().unwrap() - start[0].as_f64().unwrap(),
                        end[1].as_f64().unwrap() - start[1].as_f64().unwrap(),
                    ];
                    assert_ne!(direction, [0., 0.]);
                    let reference = json!({"kind":"cad_region","receipt_id":observed["receipt_id"],"row_index":idx+1});
                    let levels=[("ground",0,"floor-a",start,end,0),("upper",3000,"floor-b",end,start,0)].iter().map(|(id,z,group,point,landmark,rotation)|json!({"level_id":id,"elevation_mm":z,"elevation_basis":"adjustable_assumption","plan_reference":{"kind":"initial_image","image_index":1},"group":group,"registration":{"anchor_id":"nominal-common-axis","source_anchor_xy":[point[0],point[1]],"world_anchor_xy_mm":[3125,-250],"rotation_degrees":rotation,"mm_per_source_unit":1,"basis":"source_referenced","references":[reference],"direction_landmark":{"source_point_xy":[landmark[0],landmark[1]],"expected_world_direction_xy":direction,"references":[reference]}}})).collect::<Vec<_>>();
                    json!({"type":"level_schedule","subject":"building","subject_references":[{"kind":"initial_image","image_index":1}],"levels":levels})
                }
                _ => {
                    let (group, z) = if turn == 2 {
                        ("floor-a", 0)
                    } else {
                        ("floor-b", 3000)
                    };
                    assert_eq!(
                        f["floor_stage_context"]["coordinate_mode"],
                        "floor_local_mm"
                    );
                    assert_eq!(f["floor_stage_context"]["group"], group);
                    assert_eq!(f["floor_stage_context"]["elevation_mm"], z);
                    assert_eq!(
                        f["floor_stage_context"]["previous_stage_summary"]["accepted_groups"]
                            .as_array()
                            .unwrap()
                            .len(),
                        usize::from(turn > 2)
                    );
                    assert!(f["offers"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|o| o["tool"] == "component_layout"));
                    if turn == 2 {
                        if stair_lower {
                            assert!(f["offers"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .any(|o| o["tool"] == "analytic_component_layout"));
                            respond(
                                socket,
                                json!({"type":"call","tool":"analytic_component_layout","arguments":analytic_lower(group),"finish_if_prepared":true}),
                                "builder-fixture",
                            );
                            continue;
                        }
                        let mut proposal = layout(group, 0);
                        if wall_corner {
                            let proto = &mut proposal["prototypes"][0];
                            proto["parts"][2]["rect"]["origin_mm"] = json!([0, 0, 100]);
                            proto["parts"][2]["rect"]["size_mm"] = json!([2000, 100, 2900]);
                            proto["protected_voids"][0]["origin_mm"] = json!([100, 100, 100]);
                            proto["protected_voids"][0]["size_mm"] = json!([1800, 1100, 2900]);
                        }
                        if stair_revision {
                            let proto = &mut proposal["prototypes"][0];
                            let parts = proto["parts"].as_array_mut().unwrap();
                            let mut deck = parts[0].clone();
                            deck["key"] = json!("landing-deck");
                            deck["rect"]["origin_mm"][2] = json!(2750);
                            deck["rect"]["size_mm"][2] = json!(250);
                            for r in parts.iter_mut().filter(|r| r["role"] == "wall") {
                                r["rect"]["size_mm"][2] = json!(2650)
                            }
                            parts.push(deck);
                            proto["protected_voids"][0]["size_mm"][2] = json!(2650);
                        }
                        if recover_cross {
                            proposal["prototypes"][0]["extent_mm"][2] = json!(3100);
                            for part in proposal["prototypes"][0]["parts"].as_array_mut().unwrap() {
                                if part["role"] == "wall" {
                                    part["rect"]["size_mm"][2] = json!(3000);
                                }
                            }
                        }
                        json!({"type":"call","tool":"component_layout","arguments":proposal,"finish_if_prepared":true})
                    } else if turn == 4 {
                        assert_eq!(
                            f["floor_stage_context"]["registration"]["world_anchor_xy_mm"],
                            json!([3125, -250])
                        );
                        assert_eq!(
                            f["floor_stage_context"]["registration"]["rotation_degrees"],
                            180.0
                        );
                        json!({"type":"call","tool":"cad_region","arguments":{"kind":"geometry","region_xy":f["floor_stage_context"]["plan_reference"]["region_xy"],"limit":8}})
                    } else {
                        let observed = f["observations"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .find(|o| {
                                o["status"] == "cad_region_observed"
                                    && o["result"]["kind"] == "geometry"
                            })
                            .unwrap();
                        assert!(
                            observed["registered_floor_local_mm"].is_object(),
                            "registered actual source region projection absent"
                        );
                        if stair_revision {
                            let mut proposal = analytic_lower(group);
                            proposal["instances"][0]["origin_mm"][1] = json!(1200);
                            proposal["stair_plate_families"][0]["occurrences"][0]["origin_mm"][1] =
                                json!(1200);
                            respond(
                                socket,
                                json!({"type":"call","tool":"analytic_component_layout","arguments":proposal,"finish_if_prepared":true}),
                                "builder-fixture",
                            );
                            continue;
                        }
                        if stair_lower {
                            let mut proposal = layout(group, 0);
                            let p = &mut proposal["prototypes"][0];
                            let parts = p["parts"].as_array_mut().unwrap();
                            parts.remove(0);
                            for part in parts {
                                part["rect"]["origin_mm"][2] = json!(0);
                                part["rect"]["size_mm"][2] = json!(3000)
                            }
                            p["protected_voids"][0]["origin_mm"][2] = json!(0);
                            p["protected_voids"][0]["size_mm"][2] = json!(3000);
                            for i in proposal["instances"].as_array_mut().unwrap() {
                                i["origin_mm"][1] = json!(4800);
                            }
                            respond(
                                socket,
                                json!({"type":"call","tool":"component_layout","arguments":proposal,"finish_if_prepared":true}),
                                "builder-fixture",
                            );
                            continue;
                        }
                        if known_floor && !resumed {
                            let mut bad_layout = layout(group, 0);
                            bad_layout["prototypes"][0]["parts"][2]["rect"]["origin_mm"] =
                                json!([50, 0, 100]);
                            respond(
                                socket,
                                json!({"type":"call","tool":"component_layout","arguments":bad_layout,"finish_if_prepared":true}),
                                "builder-fixture",
                            );
                            continue;
                        }
                        if room_family {
                            let proposal = json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"room-upper","evidence":{"kind":"explicit_concept"},"materials":[{"key":"white","rgb":[220,220,220]}],"prototypes":[{"key":"independent","extent_mm":[300,300,3000],"parts":[{"key":"column","role":"pilotis","rect":{"origin_mm":[0,0,0],"size_mm":[300,300,3000]},"repeats":[],"material":"white","basis":"explicit_concept_assumption","photo_region_note":"Separate concept column"}],"protected_voids":[]}],"instances":[{"key":"room-main","prototype":"room-bay","group":group,"origin_mm":[0,0,0]},{"key":"independent-col","prototype":"independent","group":group,"origin_mm":[5000,0,0]}],"room_enclosure_families":[{"key":"room-bay","space_role":"room","clear_size_mm":[3000,2400],"base_mm":0,"height_mm":3000,"thickness_mm":100,"material":"white","entry":{"edge":"south","offset_mm":700,"width_mm":800,"height_mm":2100},"basis_note":"Explicit generic adjustable net room, not measured"}]});
                            respond(
                                socket,
                                json!({"type":"call","tool":"component_layout","arguments":proposal,"finish_if_prepared":true}),
                                "builder-fixture",
                            );
                            continue;
                        }
                        if recover_cross || recover_grouped {
                            respond(
                                socket,
                                json!({"type":"call","tool":"component_layout","arguments":layout(group,0),"finish_if_prepared":true}),
                                "builder-fixture",
                            );
                            continue;
                        }
                        let catalog = f["floor_stage_context"]["reuse_catalog"]
                            .as_array()
                            .unwrap();
                        assert_eq!(catalog.len(), 1);
                        let old = &catalog[0];
                        let args = json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":old["building_key"],"evidence":{"kind":"explicit_concept"},"prototypes":[],"materials":[],"instances":[{"key":"floor-b-west","prototype":old["prototype_key"],"group":group,"origin_mm":[0,0,0]},{"key":"floor-b-east","prototype":old["prototype_key"],"group":group,"origin_mm":[2000,0,0]}]});
                        json!({"type":"call","tool":"component_layout","arguments":args,"reuse_definition_ids":[old["definition_id"]],"finish_if_prepared":true})
                    }
                }
            };
            respond(socket, decision, "builder-fixture");
        }
    });
    let review_thread = thread::spawn(move || {
        for i in 0..(2
            + usize::from(revise_upper)
            + usize::from(stair_revision)
            + usize::from(recover_grouped)
            + usize::from(room_family))
        {
            let (socket, _) = supervisor.accept().unwrap();
            let req = request(&socket);
            let f = frame(&req);
            assert_eq!(f["original_task"], user);
            assert!(images(&req) >= 2);
            if i == 0 {
                assert_eq!(images(&req), 3);
                assert!(f["comparison_context"]["source_observations"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v["source_reference_receipt_id"].is_number()));
            }
            let summary = &f["current_document_summary"];
            assert_eq!(
                summary["occurrence_count"],
                if room_family {
                    [6, 13, 13][i]
                } else if stair_revision {
                    [8, 24, 23][i]
                } else if stair_lower {
                    16 + i * 4
                } else {
                    (i.min(1) + 1) * 6
                }
            );
            if i == 2 && !stair_revision && !recover_grouped && !room_family {
                assert_eq!(
                    summary["floor_stage_scope"]["stage"]["current_floor_scoped_reduction"]
                        ["choice"]["new_size_mm"],
                    75
                );
                assert_eq!(
                    summary["floor_stage_scope"]["stage"]["current_floor_scoped_reduction"]
                        ["affected_instance_count"],
                    2
                );
            }
            assert_eq!(
                summary["floor_stage_scope"]["current_level_id"],
                if i == 0 { "ground" } else { "upper" }
            );
            assert_eq!(
                summary["floor_stage_scope"]["pending_levels"]
                    .as_array()
                    .unwrap()
                    .len(),
                1 - i.min(1)
            );
            let comparison = &f["comparison_context"];
            let projection = &comparison["floor_projection_context"];
            assert_eq!(
                projection["nominal_elevation_pixel_rows"]
                    .as_array()
                    .unwrap()
                    .len(),
                2
            );
            assert_eq!(projection["native_section_available"], false);
            assert_eq!(projection["measurement_verified"], false);
            let plan = &projection["nominal_plan_anchor"];
            assert_eq!(plan["physical_alignment_verified"], false);
            let zone = comparison["native_zones"]
                .as_array()
                .unwrap()
                .iter()
                .find(|z| z["group"] == if i == 0 { "floor-a" } else { "floor-b" })
                .unwrap();
            if stair_revision && i == 1 {
                respond(
                    socket,
                    json!({"decision":"revise","deviations":["Adjust the selected staircase to narrower clear width and five lower risers"],"local_corrections":["Only change the current stair-plate family width to 1000 mm, riser counts 5 and 6, tread depths 360 and 300 mm; preserve total rise, landing, walls and earlier accepted floor."],"user_question":null}),
                    "supervisor-fixture",
                );
                continue;
            }
            if room_family && i == 1 {
                assert_eq!(
                    summary["floor_stage_scope"]["stage"]["room_enclosure_families"][0]
                        ["space_annotation"]["occupancy_is_semantic_only"],
                    true
                );
                assert_eq!(
                    summary["floor_stage_scope"]["stage"]["room_enclosure_families"][0]["entry"]
                        ["width_mm"],
                    800
                );
                respond(
                    socket,
                    json!({"decision":"revise","deviations":["Widen entry and increase nominal exterior wall thickness while keeping room net boundary."],"local_corrections":["Use room-bay typed parameters: thickness 150 mm, entry clear width 1000 mm. Preserve all earlier floor geometry and independent column."],"user_question":null}),
                    "supervisor-fixture",
                );
                continue;
            }
            if (revise_upper || recover_grouped) && i == 1 {
                respond(
                    socket,
                    json!({"decision":"revise","deviations":["Current upper floor concept needs locally wider opening"],"local_corrections":["Only on the current upper floor, reduce the left side rectangular wall X dimension to 75 mm, preserve the earlier floor and original shared definition."],"user_question":null}),
                    "supervisor-fixture",
                );
                continue;
            }
            respond(
                socket,
                json!({"decision":"accept","deviations":[],"local_corrections":[],"user_question":null,"evidence_comparisons":[{"source_observation_id":plan["source_observation_id"],"source_view":"plan","native_view":"top","native_zone_id":zone["id"],"feature":"anchor_registration","basis":"adjustable_assumption","finding":"unknown","detail":"Actual source and native panels are registered nominally only; synthetic line/circle cannot verify physical building alignment.","source_claim_index":null,"source_level_index":null}]}),
                "supervisor-fixture",
            );
        }
    });
    let config = DesktopEmbeddedConfig {
        native: native.clone(),
        native_sha,
        curl,
        curl_sha,
        provider: CompatibleProvider::Local { port: builder_port },
        model: "builder-fixture".into(),
        pdf: None,
        timeout_seconds: 10800,
        max_task_tokens: None,
        max_output_tokens: Some(4000),
    };
    let grant = DesktopAgentGrant {
        public_text: true,
        public_research: false,
        researched_concept: false,
        isolated_draft: true,
        preview: true,
    };
    let opts = DesktopAgentOptions {
        mode: DesktopAgentMode::Professional(DesktopProfessionalOptions {
            supervisor_provider: CompatibleProvider::Local {
                port: supervisor_port,
            },
            supervisor_model: "supervisor-fixture".into(),
            supervisor_vision_documentation: None,
            rounds: 16,
            max_task_tokens: 100_000,
            time_budget_seconds: 10800,
            allow_supervisor_review: true,
        }),
        source_context: None,
        attachments: vec![DesktopAttachment {
            path: drawing.clone(),
            sha256: drawing_sha.clone(),
            kind: DesktopAttachmentKind::DwgReference(DesktopDwgReferenceOptions {
                explicit_units: Some("mm".into()),
                allow_derived_text: true,
            }),
        }],
        allow_image_vision: true,
    };
    let prior_root = root.join("run");
    let mut run_root = prior_root.clone();
    let mut cli_request = json!({
        "source":{"path":drawing,"sha256":drawing_sha},
        "native":{"path":config.native,"sha256":config.native_sha},
        "curl":{"path":config.curl,"sha256":config.curl_sha},
        "builder":{"provider":"local","model":"builder-fixture","local_port":builder_port},
        "supervisor":{"provider":"local","model":"supervisor-fixture","local_port":supervisor_port},
        "supervisor_vision_documentation":null,"output_root":run_root,"prompt":user,
        "explicit_units":"mm","max_rounds":16,"total_token_budget":100000,
        "time_budget_seconds":10800,"max_output_tokens":4000,
        "grants":{"public_text":true,"isolated_draft":true,"preview":true,"derived_text":true,"image_vision":true,"supervisor_review":true},
        "pause_after_accepted_floor":continue_floor
    });
    let mut run = if headless {
        None
    } else {
        Some(EmbeddedDesktopAgentRun::start(&config, &grant, &opts, &run_root, user).unwrap())
    };
    if continue_floor {
        if let Some(worker) = &run {
            assert!(worker.floor_pause_available());
            worker.request_pause_after_floor().unwrap();
        }
    }
    let deadline = Instant::now() + Duration::from_secs(900);
    let mut status = if headless {
        headless_cmd("start", &cli_request).unwrap()
    } else {
        loop {
            let s = run.as_mut().unwrap().poll();
            if s["phase"] == "terminal" {
                break s;
            }
            assert!(
                Instant::now() < deadline,
                "progressive fixture timeout: {s}"
            );
            thread::sleep(Duration::from_millis(100));
        }
    };
    if continue_floor || known_floor {
        if !known_floor {
            assert_eq!(status["state"], "paused_after_accepted_floor", "{status}");
            assert_eq!(status["floor_continuation_available"], true);
        } else {
            assert_eq!(status["floor_continuation_available"], true, "{status}");
            assert_eq!(
                status["known_floor_failure"]["known_local_geometry_rejection"],
                true
            );
        }
        assert_eq!(status["append_eligible"], false);
        let prof = prior_root.join("professional");
        if known_floor {
            assert!(prof.join("accepted-head-01.json").is_file());
            assert!(!prof.join("floor-02/round-01/native").exists());
        } else {
            assert!(!prof.join("floor-02").exists());
        }
        let original = read(&prof.join("complete.json"));
        assert_eq!(
            original["reported_tokens"],
            if known_floor { 1170 } else { 650 }
        );
        let before = hash_tree(&prior_root);
        let request = tomoai_core::professional_floor_resume::ProfessionalFloorResumeRequest {
            prior_root: prior_root.clone(),
            prior_complete_sha256: hash(&prof.join("complete.json")),
            prior_contract_sha256: hash(&prof.join("resume-contract.json")),
            prior_schedule_sha256: hash(&prof.join("schedule.json")),
            paused_head_sha256: hash(&prof.join(if known_floor {
                "recoverable-head.json"
            } else {
                "paused-head.json"
            })),
        };
        cli_request["prior"] = serde_json::to_value(&request).unwrap();
        cli_request["output_root"] = json!(root.join("continued"));
        cli_request["pause_after_accepted_floor"] = json!(false);
        let inspection = if headless {
            headless_cmd("inspect", &cli_request).unwrap()
        } else {
            EmbeddedDesktopAgentRun::inspect_floor_continuation(
                &config,
                &grant,
                &opts,
                &root.join("continued"),
                user,
                &request,
            )
            .unwrap()
        };
        assert_eq!(inspection["eligible"], true);
        assert_eq!(inspection["next_level_index"], 1);
        assert_eq!(inspection["accepted_floor_count"], 1);
        assert_eq!(
            inspection["prior_reported_tokens"],
            original["reported_tokens"]
        );
        assert_eq!(inspection["token_usage_complete"], true);
        assert_eq!(inspection["known_failure"].is_object(), known_floor);
        assert_eq!(before, hash_tree(&prior_root));
        assert!(!root.join("continued").exists());
        if headless {
            assert!(headless_cmd("continue", &cli_request).is_err());
        } else {
            assert!(EmbeddedDesktopAgentRun::start_floor_continued(
                &config,
                &grant,
                &opts,
                &root.join("no-grant"),
                user,
                &request,
                false
            )
            .is_err());
        }
        drop(run);
        run_root = root.join("continued");
        status = if headless {
            cli_request["allow_continue"] = json!(true);
            headless_cmd("continue", &cli_request).unwrap()
        } else {
            let mut continued = EmbeddedDesktopAgentRun::start_floor_continued(
                &config, &grant, &opts, &run_root, user, &request, true,
            )
            .unwrap();
            loop {
                let s = continued.poll();
                if s["phase"] == "terminal" {
                    break s;
                }
                assert!(Instant::now() < deadline, "continued fixture timeout: {s}");
                thread::sleep(Duration::from_millis(100));
            }
        };
        assert_eq!(
            status["state"], "isolated_native_draft_verified",
            "{status}"
        );
        assert_eq!(
            status["new_segment_reported_tokens"],
            if known_floor { 390 } else { 520 }
        );
        assert_eq!(
            status["prior_provider_boundary_attempts"],
            if known_floor { 9 } else { 5 }
        );
        assert_eq!(
            status["new_segment_provider_boundary_attempts"],
            if known_floor { 3 } else { 4 }
        );
        assert_eq!(
            status["reported_tokens"],
            if known_floor { 1560 } else { 1170 }
        );
        if known_floor {
            assert!(!run_root.join("professional/floor-02-registration").exists());
        }
        assert!(!run_root.join("professional/schedule").exists());
        assert_eq!(
            hash(&run_root.join("professional/schedule.json")),
            request.prior_schedule_sha256
        );
        assert_eq!(before, hash_tree(&prior_root));
        cli_request["output_root"] = json!(root.join("duplicate"));
        cli_request["allow_continue"] = json!(false);
        let inspection = if headless {
            headless_cmd("inspect", &cli_request).unwrap()
        } else {
            EmbeddedDesktopAgentRun::inspect_floor_continuation(
                &config,
                &grant,
                &opts,
                &root.join("duplicate"),
                user,
                &request,
            )
            .unwrap()
        };
        assert_eq!(inspection["eligible"], false);
        assert_eq!(inspection["reason"], "already_claimed");
        if headless {
            cli_request["allow_continue"] = json!(true);
            assert!(headless_cmd("continue", &cli_request).is_err());
        } else {
            assert!(EmbeddedDesktopAgentRun::start_floor_continued(
                &config,
                &grant,
                &opts,
                &root.join("duplicate"),
                user,
                &request,
                true
            )
            .is_err());
        }
        let first = read(&prof.join("floor-01/round-01/floor-accumulation/stage.json"));
        let second =
            read(&run_root.join("professional/floor-02/round-01/floor-accumulation/stage.json"));
        assert_eq!(
            second["previous_checkpoint_sha256"],
            first["native_checkpoint_sha256"]
        );
        assert_eq!(second["previous_floor_geometry_and_graph_preserved"], true);
        assert_eq!(second["cross_floor_definition_reuse_verified"], true);
        assert_eq!(
            status["progressive_floor_workflow"]["accepted_floors"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(hash(&drawing), drawing_sha);
        std::fs::write(
            root.join("status.json"),
            serde_json::to_vec_pretty(&status).unwrap(),
        )
        .unwrap();
        build_thread.join().unwrap();
        review_thread.join().unwrap();
        return;
    }
    fs::write(
        root.join("status.json"),
        serde_json::to_vec_pretty(&status).unwrap(),
    )
    .unwrap();
    assert_eq!(
        status["state"], "isolated_native_draft_verified",
        "{status}"
    );
    assert_eq!(status["supervisor_accepted"], true);
    assert_eq!(status["append_eligible"], true);
    assert_eq!(
        status["occurrence_count"],
        if room_family {
            13
        } else if stair_revision {
            23
        } else if stair_lower {
            20
        } else {
            12
        }
    );
    assert_eq!(
        status["reported_tokens"],
        if recover_grouped {
            1560
        } else if revise_upper || stair_revision || room_family {
            1430
        } else if recover_cross {
            1300
        } else {
            1170
        }
    );
    assert_eq!(status["actual_remote_model_calls"], 0);
    assert_eq!(
        status["provider_boundary_attempts"],
        if recover_grouped {
            12
        } else if revise_upper || stair_revision || room_family {
            11
        } else if recover_cross {
            10
        } else {
            9
        }
    );
    let ground = run_root.join("professional/floor-01/round-01");
    let builder = read(&ground.join("receipt.json"));
    let review = read(&ground.join("supervisor.json"));
    let crop = &builder["local_query_images"][0];
    assert_eq!(
        hash(Path::new(crop["transport_path"].as_str().unwrap())),
        crop["transport_sha256"].as_str().unwrap()
    );
    assert!(review["reference_sha256"]
        .as_array()
        .unwrap()
        .contains(&crop["transport_sha256"]));
    let proof = read(&run_root.join("professional/complete.json"));
    assert_eq!(
        proof["progressive_floor_workflow"]["accepted_floors"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        proof["progressive_floor_workflow"]["source_unchanged"],
        true
    );
    assert_eq!(hash(&drawing), drawing_sha);
    let first =
        read(&run_root.join("professional/floor-01/round-01/floor-accumulation/stage.json"));
    if stair_revision {
        let original =
            read(&run_root.join("professional/floor-02/round-01/floor-accumulation/stage.json"));
        let revised =
            read(&run_root.join("professional/floor-02/round-02/floor-accumulation/stage.json"));
        assert_eq!(original["native_occurrences"], 24);
        assert_eq!(revised["native_occurrences"], 23);
        assert_eq!(
            revised["previous_checkpoint_sha256"],
            first["native_checkpoint_sha256"]
        );
        assert_eq!(revised["previous_floor_geometry_and_graph_preserved"], true);
        assert_eq!(
            revised["stair_family_regeneration"]["after_parameters"]["clear_width_mm"],
            1000
        );
        assert_eq!(
            revised["stair_family_regeneration"]["native_history_undo_steps"],
            1
        );
        assert!(proof["design_confirmation_notices"]
            .as_array()
            .unwrap()
            .iter()
            .any(
                |r| r["local_change"]["state"] == "isolated_same_history_stair_family_regenerated"
            ));
        assert_eq!(hash(&drawing), drawing_sha);
        build_thread.join().unwrap();
        review_thread.join().unwrap();
        return;
    }
    if room_family {
        let previous =
            read(&run_root.join("professional/floor-02/round-01/floor-accumulation/stage.json"));
        let revised =
            read(&run_root.join("professional/floor-02/round-02/floor-accumulation/stage.json"));
        let receipt = read(&run_root.join("professional/floor-02/round-02/native/result.json"));
        assert_eq!(
            receipt["room_parameter_transition"]["net_space_preserved"],
            true
        );
        assert_eq!(
            receipt["room_parameter_transition"]["after"]["parameter_recipe"]["thickness_mm"],
            150
        );
        assert_eq!(
            receipt["room_parameter_transition"]["after"]["parameter_recipe"]["entry"]["width_mm"],
            1000
        );
        assert_eq!(
            receipt["world_proof"]["updated_room_entry_world"][0]["size_mm"],
            json!([1000, 150, 2100])
        );
        assert_eq!(
            previous["room_enclosure_families"][0]["space_annotation"],
            revised["room_enclosure_families"][0]["space_annotation"]
        );
        assert_eq!(revised["previous_floor_geometry_and_graph_preserved"], true);
        assert_eq!(
            revised["previous_checkpoint_sha256"],
            first["native_checkpoint_sha256"]
        );
        assert_eq!(receipt["native_undo_steps"], 1);
        assert!(proof["design_confirmation_notices"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["kind"] == "room_parameter_confirmation"));
        build_thread.join().unwrap();
        review_thread.join().unwrap();
        return;
    }
    if wall_corner {
        assert_eq!(
            first["wall_endpoint_junctions"]["changes"][0]["union_preserved_exactly"],
            true
        );
        assert_eq!(
            first["wall_endpoint_junctions"]["changes"][0]["after"]["origin_mm"],
            json!([0, 100, 100])
        );
        assert_eq!(
            first["wall_endpoint_junctions"]["changes"][0]["removed_duplicate_volume_mm3"],
            "29000000"
        );
        assert!(proof["progressive_floor_workflow"]["accepted_floors"][0]
            ["wall_endpoint_junctions"]
            .is_object());
    }
    if recover_grouped {
        let original =
            run_root.join("professional/floor-02/round-01/native/document/master.checkpoint.json");
        let rejected = run_root.join("professional/floor-02/round-02/native");
        let bad = read(&rejected.join("grouped-geometry-rejection.json"));
        assert_eq!(bad["source_checkpoint_sha256"], hash(&original));
        assert_eq!(bad["source_document_started"], false);
        assert!(!rejected.join("source.checkpoint.json").exists());
        assert!(bad["world_proof"]["conflicts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["kind"] == "added_protected_void_intrusion"));
        let good =
            read(&run_root.join("professional/floor-02/round-03/floor-accumulation/stage.json"));
        assert_eq!(
            good["previous_checkpoint_sha256"],
            first["native_checkpoint_sha256"]
        );
        assert_eq!(good["previous_floor_geometry_and_graph_preserved"], true);
        assert!(proof["design_confirmation_notices"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["local_change"]["state"] == "actual_grouped_local_revision_resolved"));
        build_thread.join().unwrap();
        review_thread.join().unwrap();
        return;
    }
    if recover_cross {
        assert_eq!(
            status["design_confirmation_notices"],
            proof["design_confirmation_notices"]
        );
        let bad =
            read(&run_root.join(
                "professional/floor-02/round-01/floor-accumulation/cross-floor-conflict.json",
            ));
        assert!(bad["conflict_count"].as_u64().unwrap() > 0);
        let good =
            read(&run_root.join("professional/floor-02/round-02/floor-accumulation/stage.json"));
        assert_eq!(
            good["previous_checkpoint_sha256"],
            first["native_checkpoint_sha256"]
        );
        assert_eq!(good["previous_floor_geometry_and_graph_preserved"], true);
        assert!(proof["design_confirmation_notices"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["local_change"]["state"]
                == "actual_nominal_cross_floor_conflict_resolved_before_append"));
        build_thread.join().unwrap();
        review_thread.join().unwrap();
        return;
    }
    let second =
        read(&run_root.join("professional/floor-02/round-01/floor-accumulation/stage.json"));
    assert_eq!(
        second["previous_checkpoint_sha256"],
        first["native_checkpoint_sha256"]
    );
    assert_eq!(
        second["native_revision"].as_u64().unwrap(),
        first["native_revision"].as_u64().unwrap() + 1
    );
    assert_eq!(second["same_history_append_verified"], true);
    assert_eq!(second["previous_floor_geometry_and_graph_preserved"], true);
    assert_eq!(first["anchor_id"], second["anchor_id"]);
    assert_eq!(first["world_anchor_xy_mm"], second["world_anchor_xy_mm"]);
    if stair_lower {
        assert_eq!(
            first["analytic_current_floor"]["verified_occurrence_count"],
            16
        );
        assert_eq!(second["floor_occurrences"], 4);
        assert_eq!(second["nominal_cross_floor_overlap_checked"], true);
        let cp = read(Path::new(
            proof["latest_verified_native"]["checkpoint"]
                .as_str()
                .unwrap(),
        ));
        let graph = &cp["edits"].as_array().unwrap().last().unwrap()["document"];
        assert_eq!(graph["groups"].as_array().unwrap().len(), 2);
        assert!(graph["objects"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["name"].as_str().unwrap().contains("continuous-plate")));
        build_thread.join().unwrap();
        review_thread.join().unwrap();
        return;
    }
    assert_eq!(second["cross_floor_definition_reuse_verified"], true);
    assert_eq!(
        proof["progressive_floor_workflow"]["cross_floor_definition_reuse_verified"],
        !revise_upper
    );
    let final_cp = read(Path::new(
        proof["latest_verified_native"]["checkpoint"]
            .as_str()
            .unwrap(),
    ));
    let graph = &final_cp["edits"].as_array().unwrap().last().unwrap()["document"];
    assert_eq!(
        graph["definitions"].as_array().unwrap().len(),
        if revise_upper { 3 } else { 1 }
    );
    assert_eq!(
        graph["objects"].as_array().unwrap().len(),
        if revise_upper { 9 } else { 3 }
    );
    assert_eq!(graph["instances"].as_array().unwrap().len(), 4);
    assert_eq!(graph["groups"].as_array().unwrap().len(), 2);
    let definition = &graph["definitions"][0]["id"];
    for instance in graph["instances"].as_array().unwrap() {
        let name = instance["name"].as_str().unwrap();
        if revise_upper && name.starts_with("floor-b") {
            assert_ne!(&instance["definition"], definition);
        } else {
            assert_eq!(&instance["definition"], definition);
        }
        let instance_def = graph["definitions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["id"] == instance["definition"])
            .unwrap();
        let left = instance_def["members"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|id| {
                graph["objects"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|o| o["id"] == *id && o["name"].as_str().unwrap().contains("-left-"))
            })
            .unwrap();
        let b: Value =
            serde_json::from_str(left["geometry"]["entity"]["archive"].as_str().unwrap()).unwrap();
        assert_eq!(
            b["vertices"].as_array().unwrap().last().unwrap()["position"]["x"].as_f64(),
            Some(if revise_upper && name.starts_with("floor-b") {
                0.075
            } else {
                0.1
            })
        );
        let world = [
            instance["metre_transform"][0][3].as_f64().unwrap(),
            instance["metre_transform"][1][3].as_f64().unwrap(),
            instance["metre_transform"][2][3].as_f64().unwrap(),
        ];
        assert_eq!(
            world,
            [
                if name.ends_with("east") { 5.125 } else { 3.125 },
                -0.25,
                if name.starts_with("floor-b") {
                    3.0
                } else {
                    0.0
                }
            ]
        );
    }
    if revise_upper {
        assert_eq!(
            proof["progressive_floor_workflow"]
                ["cross_floor_reuse_before_scoped_revision_verified"],
            true
        );
        let upper = &proof["progressive_floor_workflow"]["accepted_floors"][1];
        assert_eq!(upper["native_revision"], 12);
        assert_eq!(upper["scoped_revision"]["base_revision"], 11);
        assert_eq!(
            upper["scoped_revision"]["affected_instance_ids"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        let before =
            read(&run_root.join(
                "professional/floor-02/round-01/floor-accumulation/accumulated.checkpoint.json",
            ));
        let prior = &before["edits"].as_array().unwrap().last().unwrap()["document"];
        assert_eq!(graph["groups"], prior["groups"]);
        assert_eq!(
            graph["instances"].as_array().unwrap()[..2],
            prior["instances"].as_array().unwrap()[..2]
        );
        assert_eq!(graph["definitions"][0], prior["definitions"][0]);
        assert_eq!(
            graph["objects"].as_array().unwrap()[..3],
            prior["objects"].as_array().unwrap()[..]
        );
        assert_eq!(
            final_cp["edits"].as_array().unwrap()[..before["edits"].as_array().unwrap().len()],
            before["edits"].as_array().unwrap()[..]
        );
        let undo_batch = root.join("undo.batch.json");
        let undo = root.join("undo.checkpoint.json");
        fs::write(&undo_batch,json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":12,"commands":[{"type":"undo"}]}).to_string()).unwrap();
        let r = std::process::Command::new(&native)
            .args(["kernel", "apply", "--commands"])
            .arg(&undo_batch)
            .arg("--checkpoint-in")
            .arg(
                proof["latest_verified_native"]["checkpoint"]
                    .as_str()
                    .unwrap(),
            )
            .arg("--checkpoint-out")
            .arg(&undo)
            .output()
            .unwrap();
        assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
        let u = read(&undo);
        assert_eq!(u["cursor"], before["cursor"]);
        assert_eq!(
            &u["edits"][u["cursor"].as_u64().unwrap() as usize - 1]["document"],
            prior
        );
    }
    for n in 1..=2 {
        let base = run_root.join(format!("professional/floor-{n:02}/round-01"));
        let cache = read(&base.join("cad-source/source-cache-binding.json"));
        assert_eq!(cache["initial_native_projection_calls"], 0);
        assert_eq!(cache["reused_initial_image_count"], 1);
        assert_eq!(cache["fresh_native_regional_query_session"], true);
        let scheduled = read(&run_root.join("professional/schedule.json"));
        let pins = scheduled["local_source_images"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["sha256"].clone())
            .collect::<Vec<_>>();
        assert_eq!(cache["image_sha256"], json!(pins));
        assert!(!base.join("cad-source/projections/overview.png").exists());
        if n == 2 {
            assert!(base.join("cad-source/projections/query-001.json").is_file());
        }
        let binding = read(&base.join("native/agent-binding.json"));
        let registration = &binding["source_evidence"]["floor_stage_registration"];
        assert_eq!(registration["world_anchor_xy_mm"], json!([3125, -250]));
        assert_ne!(
            registration["local_arguments_sha256"],
            registration["world_arguments_sha256"]
        );
        assert_eq!(registration["prototype_geometry_changed"], false);
    }
    let levels = proof["progressive_floor_workflow"]["planned_levels"]
        .as_array()
        .unwrap();
    assert_ne!(
        levels[0]["registration"]["source_anchor_xy"],
        levels[1]["registration"]["source_anchor_xy"]
    );
    assert_eq!(
        levels[0]["registration"]["direction_advisory"]["state"],
        "nominal_direction_aligned"
    );
    assert_eq!(
        levels[1]["registration"]["direction_advisory"]["state"],
        "nominal_direction_conflict"
    );
    let revisions = proof["progressive_floor_workflow"]["registration_revisions"]
        .as_array()
        .unwrap();
    assert_eq!(revisions.len(), 1);
    assert_eq!(revisions[0]["level_id"], "upper");
    assert_eq!(revisions[0]["state"], "revised_nominal");
    assert_eq!(
        revisions[0]["prior_checkpoint_sha256"],
        first["native_checkpoint_sha256"]
    );
    assert_eq!(revisions[0]["native_geometry_generated"], false);
    assert_eq!(
        revisions[0]["original_registration"]["rotation_degrees"],
        0.0
    );
    assert_eq!(revisions[0]["registration"]["rotation_degrees"], 180.0);
    assert_eq!(
        revisions[0]["registration"]["direction_advisory"]["state"],
        "nominal_direction_aligned"
    );
    assert_eq!(revisions[0]["registration"]["orientation_verified"], false);
    let actual_review = &status["last_supervisor_review"]["reference_evidence_review"];
    assert_eq!(
        actual_review["comparisons"][0]["source_and_native_view_ids_bound"],
        true
    );
    assert_eq!(
        actual_review["comparisons"][0]["effective_finding"],
        "unknown"
    );
    assert_eq!(
        actual_review["floor_projection_context"]["native_section_available"],
        false
    );
    assert_eq!(actual_review["engineering_verified"], false);
    build_thread.join().unwrap();
    review_thread.join().unwrap();
}

#[test]
#[ignore = "actual catalog candidate floor delivery and two native floors, local roles only"]
fn actual_catalog_candidate_floor_delivery() {
    run_catalog_candidate_floor_delivery(false, false);
}
#[test]
#[ignore = "actual prior accepted Block derived into independent target-floor native geometry"]
fn actual_prior_floor_block_variant_delivery() {
    run_catalog_candidate_floor_delivery(true, false);
}
#[test]
#[ignore = "actual model semantic subgroup labels normalized to one native registered floor Group"]
fn actual_floor_owner_semantic_group_delivery() {
    run_catalog_candidate_floor_delivery(false, true);
}
fn run_catalog_candidate_floor_delivery(derive: bool, semantic_subgroups: bool) {
    let root = PathBuf::from(std::env::var_os("TOMOAI_PROGRESSIVE_DWG_PROOF").unwrap());
    fs::create_dir(&root).unwrap();
    let native = PathBuf::from(std::env::var_os("TOMOAI_FLOOR_TEST_NATIVE").unwrap());
    let native_sha = std::env::var("TOMOAI_FLOOR_TEST_NATIVE_SHA").unwrap();
    let drawing = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_SYNTHETIC_DWG").unwrap());
    let drawing_sha = hash(&drawing);
    let curl = PathBuf::from(std::env::var_os("TOMOAI_COMPAT_CURL").unwrap());
    let curl_sha = hash(&curl);
    let builder = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let builder_port = builder.local_addr().unwrap().port();
    let supervisor = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let supervisor_port = supervisor.local_addr().unwrap().port();
    let b = thread::spawn(move || {
        let mut ids = Vec::<Value>::new();
        let mut regions = Vec::<Value>::new();
        let mut catalog_id = Value::Null;
        for turn in 0..7 {
            let (socket, _) = builder.accept().unwrap();
            let req = request(&socket);
            let f = frame(&req);
            let decision = match turn {
                0 => {
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"reference_set_catalog","offset":0,"limit":16}})
                }
                1 => {
                    let o = f["observations"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|o| o["result"]["schema"] == "tomoai.dwg-reference-set-catalog/1")
                        .unwrap();
                    let rows = o["result"]["sheets"].as_array().unwrap();
                    assert!(rows.len() >= 2);
                    ids = rows.iter().take(2).map(|r| r["sheet_id"].clone()).collect();
                    assert_ne!(ids[0], ids[1]);
                    regions = rows
                        .iter()
                        .take(2)
                        .map(|r| r["region_xy"].clone())
                        .collect();
                    catalog_id = o["receipt_id"].clone();
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"source_curves","region_xy":regions[0],"limit":32}})
                }
                2 => {
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"source_curves","region_xy":regions[1],"limit":32}})
                }
                3 => {
                    let pages = f["observations"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter(|o| o["result"]["evidence_kind"] == "curves")
                        .collect::<Vec<_>>();
                    assert_eq!(pages.len(), 2);
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"compare_axis_candidates","first_receipt_id":pages[0]["receipt_id"],"second_receipt_id":pages[1]["receipt_id"]}})
                }
                4 => {
                    let axis = f["observations"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|o| {
                            o["result"]["schema"] == "tomoai.cad-axis-registration-candidates/1"
                        })
                        .unwrap();
                    assert_eq!(
                        axis["result"]["axis_grid_fingerprint"]["physical_registration_verified"],
                        false
                    );
                    let levels=[("ground",0,"floor-a"),("upper",3000,"floor-b")].iter().enumerate().map(|(i,(id,z,g))|json!({"level_id":id,"elevation_mm":z,"elevation_basis":"adjustable_assumption","group":g,"plan_reference":{"kind":"cad_region","receipt_id":catalog_id,"row_index":i+1},"registration":{"anchor_id":"shared","world_anchor_xy_mm":[0,0],"basis":"adjustable_assumption"}})).collect::<Vec<_>>();
                    json!({"type":"level_schedule","subject":"building","subject_references":[{"kind":"initial_image","image_index":1}],"levels":levels})
                }
                i => {
                    let plan = &f["floor_stage_context"]["plan_reference"];
                    assert_eq!(plan["kind"], "reference_set_candidate");
                    assert_eq!(plan["sheet_id"], ids[i - 5]);
                    assert!(f["floor_stage_context"]["registration"]["source_anchor_xy"].is_null());
                    let selected = f["cad_drawing"]["images"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|x| x["sheet_id"] == ids[i - 5])
                        .unwrap();
                    assert_eq!(selected["sha256"], plan["native_png_sha256"]);
                    assert_eq!(images(&req), 2);
                    let g = if i == 5 { "floor-a" } else { "floor-b" };
                    if i == 6 && derive {
                        let offered = f["floor_stage_context"]["reuse_catalog"]
                            .as_array()
                            .unwrap();
                        let base = offered
                            .iter()
                            .find(|r| r["source_level_id"] == "ground")
                            .unwrap();
                        assert_eq!(base["parts"].as_array().unwrap().len(), 3);
                        assert_eq!(base["source_world_instances"].as_array().unwrap().len(), 2);
                        let members = base["parts"].as_array().unwrap();
                        assert!(members.iter().any(|p| p["key"] == "left"
                            && p["role"] == "wall"
                            && p["rect"]["size_mm"] == json!([100, 1200, 2900])));
                        let mut arguments = layout(g, 0);
                        arguments["prototypes"] = json!([]);
                        arguments["materials"] = json!([]);
                        let key = "upper-rebuild";
                        for row in arguments["instances"].as_array_mut().unwrap() {
                            row["prototype"] = json!(key);
                        }
                        let part = |k: &str, o: [i64; 3], s: [i64; 3]| json!({"key":k,"role":"wall","material":"white","rect":{"origin_mm":o,"size_mm":s},"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Synthetic variant opening"});
                        json!({"type":"call","tool":"component_layout","arguments":arguments,"derive_definition_variants":[{"definition_id":base["definition_id"],"variant":{"key":key,"extent_mm":[2000,1200,3400],"part_overrides":[{"key":"left","size_mm":[100,1200,3300]}],"protected_voids":[{"origin_mm":[100,0,100],"size_mm":[1800,1200,3300]},{"origin_mm":[1900,300,100],"size_mm":[100,600,2100]}]},"remove_part_keys":["right"],"additional_parts":[part("right-a",[1900,0,100],[100,300,3300]),part("right-b",[1900,900,100],[100,300,3300]),part("lintel",[1900,300,2200],[100,600,1200])]}],"finish_if_prepared":true})
                    } else {
                        {
                            let mut args = layout(g, 0);
                            if semantic_subgroups {
                                for (i, row) in args["instances"]
                                    .as_array_mut()
                                    .unwrap()
                                    .iter_mut()
                                    .enumerate()
                                {
                                    row["group"] = json!(if i == 0 { "shell" } else { "core" });
                                }
                            }
                            json!({"type":"call","tool":"component_layout","arguments":args,"finish_if_prepared":true})
                        }
                    }
                }
            };
            respond(socket, decision, "builder-fixture");
        }
    });
    let s = thread::spawn(move || {
        for _ in 0..2 {
            let (socket, _) = supervisor.accept().unwrap();
            let req = request(&socket);
            assert_eq!(images(&req), 3);
            respond(
                socket,
                json!({"decision":"accept","deviations":[],"local_corrections":[],"user_question":null}),
                "supervisor-fixture",
            );
        }
    });
    let config = DesktopEmbeddedConfig {
        native,
        native_sha,
        curl,
        curl_sha,
        provider: CompatibleProvider::Local { port: builder_port },
        model: "builder-fixture".into(),
        pdf: None,
        timeout_seconds: 10800,
        max_task_tokens: None,
        max_output_tokens: Some(4000),
    };
    let grant = DesktopAgentGrant {
        public_text: true,
        public_research: false,
        researched_concept: false,
        isolated_draft: true,
        preview: true,
    };
    let opts = DesktopAgentOptions {
        mode: DesktopAgentMode::Professional(DesktopProfessionalOptions {
            supervisor_provider: CompatibleProvider::Local {
                port: supervisor_port,
            },
            supervisor_model: "supervisor-fixture".into(),
            supervisor_vision_documentation: None,
            rounds: 16,
            max_task_tokens: 250_000,
            time_budget_seconds: 10800,
            allow_supervisor_review: true,
        }),
        source_context: None,
        attachments: vec![DesktopAttachment {
            path: drawing.clone(),
            sha256: drawing_sha.clone(),
            kind: DesktopAttachmentKind::DwgReference(DesktopDwgReferenceOptions {
                explicit_units: Some("mm".into()),
                allow_derived_text: true,
            }),
        }],
        allow_image_vision: true,
    };
    let run_root = root.join("run");
    let mut run = EmbeddedDesktopAgentRun::start(
        &config,
        &grant,
        &opts,
        &run_root,
        "Build an adjustable concept from these drawings",
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(900);
    let status = loop {
        let v = run.poll();
        if v["phase"] == "terminal" {
            break v;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(
        status["state"], "isolated_native_draft_verified",
        "{status}"
    );
    assert_eq!(status["reported_tokens"], 1170);
    let notices = status["design_confirmation_notices"].as_array().unwrap();
    let pending = notices
        .iter()
        .find(|n| n["kind"] == "source_alignment_confirmation")
        .unwrap();
    assert_eq!(pending["levels"].as_array().unwrap().len(), 2);
    assert_eq!(
        pending["source_axis_evidence"]["physical_registration_verified"],
        false
    );
    assert_eq!(
        pending["source_axis_evidence"]["comparisons"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let compared = &pending["source_axis_evidence"]["comparisons"][0];
    assert_eq!(compared["source_observations"].as_array().unwrap().len(), 2);
    assert!(compared["source_observations"]
        .as_array()
        .unwrap()
        .iter()
        .all(|v| v["exact_plan_region_level_candidates"]
            .as_array()
            .unwrap()
            .len()
            == 1));
    assert!(pending["levels"]
        .as_array()
        .unwrap()
        .iter()
        .all(|l| l["source_anchor_xy"].is_null() && l["source_scale_verified"] == false));
    assert_eq!(status["actual_remote_model_calls"], 0);
    assert_eq!(hash(&drawing), drawing_sha);
    let done = read(&run_root.join("professional/complete.json"));
    assert_eq!(
        done["progressive_floor_workflow"]["accepted_floors"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    for (i, l) in done["progressive_floor_workflow"]["planned_levels"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        let p = l["plan_reference"]["native_png_sha256"].as_str().unwrap();
        let receipt = read(&run_root.join(format!(
            "professional/floor-{:02}/round-01/receipt.json",
            i + 1
        )));
        assert!(
            receipt["provider_http_receipts"][0]["local_reference_image_sha256"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == p)
        );
        assert_eq!(l["source_confirmation_required"], true);
    }
    if semantic_subgroups {
        for i in 1..=2 {
            let p = run_root.join(format!(
                "professional/floor-{i:02}/round-01/native/agent-draft-result.json"
            ));
            let v = read(&p);
            let registration = &v["binding"]["source_evidence"]["floor_stage_registration"];
            let mappings = registration["instance_origins"].as_array().unwrap();
            assert_eq!(mappings.len(), 2);
            assert!(mappings.iter().all(|m| m["group_label_normalized"] == true));
            assert_eq!(mappings[0]["declared_semantic_group"], "shell");
            assert_eq!(mappings[1]["declared_semantic_group"], "core");
            assert_eq!(registration["native_subgroups_created"], false);
        }
    }
    if derive {
        let rows = done["progressive_floor_workflow"]["accepted_floors"]
            .as_array()
            .unwrap();
        let proof = &rows[1]["derived_definition_variants"]["derived"][0];
        assert_ne!(
            proof["source_definition_id"],
            proof["derived_definition_id"]
        );
        assert_eq!(proof["source_definition_modified"], false);
        assert_eq!(proof["native_target_definition_present"], true);
        assert_eq!(proof["previous_floor_geometry_and_graph_preserved"], true);
        assert_ne!(
            proof["source_plan_candidate"]["sheet_id"],
            proof["target_plan_candidate"]["sheet_id"]
        );
        assert_eq!(proof["source_registration_verified"], false);
        assert_eq!(rows[1]["cross_floor_definition_reuse_verified"], false);
        assert_eq!(rows[1]["native_occurrences"], 16);
        assert!(notices
            .iter()
            .any(|n| n["kind"] == "prior_floor_block_variant_confirmation"
                && n["confirmation_required"] == true));
        let lower = read(
            &run_root.join("professional/floor-01/round-01/native/document/master.checkpoint.json"),
        );
        let upper =
            read(&run_root.join(
                "professional/floor-02/round-01/floor-accumulation/accumulated.checkpoint.json",
            ));
        let before = &lower["edits"][lower["cursor"].as_u64().unwrap() as usize - 1]["document"];
        let after = &upper["edits"][upper["cursor"].as_u64().unwrap() as usize - 1]["document"];
        for table in ["definitions", "objects", "instances", "groups"] {
            for original in before[table].as_array().unwrap() {
                assert!(
                    after[table]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|row| row == original),
                    "preceding accepted native row changed in {table}"
                );
            }
        }
        assert_eq!(after["definitions"].as_array().unwrap().len(), 2);
        let recipe = read(
            &run_root.join("professional/floor-02/round-01/native/accepted-layout-recipe.json"),
        );
        let p = &recipe["prototypes"][0];
        assert_eq!(p["extent_mm"], json!([2000, 1200, 3400]));
        assert!(p["parts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["key"] == "lintel"));
        assert!(p["parts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["key"] == "left" && p["rect"]["size_mm"] == json!([100, 1200, 3300])));
        assert_eq!(p["protected_voids"].as_array().unwrap().len(), 2);
    }
    b.join().unwrap();
    s.join().unwrap();
}
