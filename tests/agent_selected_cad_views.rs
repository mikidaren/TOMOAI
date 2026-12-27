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
fn source_data_uri(bytes: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::from("data:image/png;base64,");
    for chunk in bytes.chunks(3) {
        let n = ((chunk[0] as u32) << 16)
            | ((chunk.get(1).copied().unwrap_or(0) as u32) << 8)
            | (chunk.get(2).copied().unwrap_or(0) as u32);
        s.push(A[((n >> 18) & 63) as usize] as char);
        s.push(A[((n >> 12) & 63) as usize] as char);
        s.push(if chunk.len() > 1 {
            A[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        s.push(if chunk.len() > 2 {
            A[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    s
}
fn source_uris(req: &Value) -> Vec<&str> {
    req["messages"][1]["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x["image_url"]["url"].as_str())
        .collect()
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
    json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":format!("public-{group}"),"evidence":{"kind":"explicit_concept"},"materials":[{"key":"white","rgb":[220,220,220]}],"prototypes":[{"key":proto,"extent_mm":[2000,1200,3000],"parts":[part("slab","floor",[0,0,0],[2000,1200,100]),part("left","wall",[0,0,100],[100,1200,2900]),part("wall_right_with_long_identifier","wall",[1900,0,100],[100,1200,2900])],"protected_voids":[{"origin_mm":[100,0,100],"size_mm":[1800,1200,2900]}]}],"instances":[{"key":format!("{group}-west"),"prototype":proto,"group":group,"origin_mm":[0,0,z]},{"key":format!("{group}-east"),"prototype":proto,"group":group,"origin_mm":[2000,0,z]}]})
}
fn native_checkpoint_exists(root: &Path) -> bool {
    fs::read_dir(root)
        .map(|entries| {
            entries.map(|entry| entry.unwrap().path()).any(|p| {
                if p.is_dir() {
                    native_checkpoint_exists(&p)
                } else {
                    p.file_name()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| s.ends_with("checkpoint.json"))
                }
            })
        })
        .unwrap_or(false)
}
fn read(p: &Path) -> Value {
    serde_json::from_slice(&fs::read(p).unwrap()).unwrap()
}
#[test]
#[ignore = "actual pinned DWG/native append/curl and local role protocol only"]
fn actual_selected_source_crop_seen_by_builder_and_supervisor() {
    run_fixture(false);
}
#[test]
#[ignore = "actual pinned DWG source continuation, native append and supervisor"]
fn actual_completed_source_segment_continues_without_replay() {
    run_fixture(true);
}
fn fingerprint(root: &Path) -> std::collections::BTreeMap<PathBuf, String> {
    fn visit(root: &Path, dir: &Path, out: &mut std::collections::BTreeMap<PathBuf, String>) {
        for row in fs::read_dir(dir).unwrap() {
            let p = row.unwrap().path();
            if p.is_dir() {
                visit(root, &p, out)
            } else {
                out.insert(p.strip_prefix(root).unwrap().to_owned(), hash(&p));
            }
        }
    }
    let mut out = std::collections::BTreeMap::new();
    visit(root, root, &mut out);
    out
}
fn poll_terminal(run: &mut EmbeddedDesktopAgentRun) -> Value {
    let deadline = Instant::now() + Duration::from_secs(900);
    loop {
        let s = run.poll();
        if s["phase"] == "terminal" {
            return s;
        }
        assert!(
            Instant::now() < deadline,
            "progressive fixture timeout: {s}"
        );
        thread::sleep(Duration::from_millis(100));
    }
}
fn run_fixture(continued: bool) {
    let root = PathBuf::from(std::env::var_os("TOMOAI_SELECTED_CAD_PROOF").unwrap());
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
    let builder_run_root = root.join("run/professional");
    let retained_crop_path =
        root.join("prior/professional/schedule/cad-source/projections/query-002.transport.png");
    let chosen_crop = std::sync::Arc::new(std::sync::Mutex::new(None::<String>));
    let builder_crop = chosen_crop.clone();
    let review_crop = chosen_crop.clone();
    let build_thread = thread::spawn(move || {
        for actual_turn in 0..9 {
            let turn = if continued && actual_turn == 1 {
                1
            } else if actual_turn >= 2 {
                actual_turn - 1
            } else {
                actual_turn
            };
            let (socket, _) = builder.accept().unwrap();
            let req = request(&socket);
            let f = frame(&req);
            // Native source-only observation may consume a real response but
            // cannot authorize a floor build before the plan and registration.
            if actual_turn == 1 && !continued {
                assert_eq!(f["original"], user);
                assert!(images(&req) > 0);
                assert!(f["observations"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|o| o["status"] == "cad_region_observed"
                        && o["result"]["kind"] == "geometry"));
                assert!(f["offers"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|o| o["tool"] == "cad_region"));
                assert!(!builder_run_root.join("floor-01").exists());
                assert!(!native_checkpoint_exists(&builder_run_root));
                let levels = vec![
                    json!({"level_id":"ground","elevation_mm":0,"elevation_basis":"adjustable_assumption","group":"floor-a"}),
                    json!({"level_id":"upper","elevation_basis":"unknown","group":"floor-b"}),
                ];
                respond(
                    socket,
                    json!({"type":"level_schedule","subject":"building","subject_references":[{"kind":"initial_image","image_index":1}],"levels":levels}),
                    "builder-fixture",
                );
                continue;
            }
            if continued && actual_turn == 2 {
                assert!(f["observations"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(
                        |o| o["status"] == "cad_region_observed" && o["result"]["kind"] == "visual"
                    ));
                let exact_crop = source_data_uri(&fs::read(&retained_crop_path).unwrap());
                assert!(source_uris(&req).contains(&exact_crop.as_str()));
                *builder_crop.lock().unwrap() = Some(exact_crop);
                respond(
                    socket,
                    json!({"type":"stop","reason":"need_evidence"}),
                    "builder-fixture",
                );
                continue;
            }
            if actual_turn == 2 {
                assert!(
                    !builder_run_root.join("floor-01").exists(),
                    "incomplete level schedule must never start a native floor"
                );
                assert!(!native_checkpoint_exists(&builder_run_root));
                assert!(f["offers"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|o| o["tool"] == "cad_region"));
                let need = f["observations"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|o| o["status"] == "architectural_level_schedule_needs_evidence")
                    .expect("incomplete schedule must remain in real source-only research");
                // Exact missing rows are verified against the host receipt,
                // not invented from the subsequent completed source schedule.
                assert_eq!(need["review"]["ready"], false);
                assert_eq!(need["result"]["ready_for_progressive_floor_stages"], false);
                assert_eq!(need["result"]["concept_execution_ready"], false);
                let missing = need["missing"]
                    .as_array()
                    .expect("per-level missing source evidence");
                assert_eq!(missing.len(), 2);
                for id in ["ground", "upper"] {
                    let row = missing.iter().find(|r| r["level_id"] == id).unwrap();
                    assert!(row.to_string().contains("plan_reference"));
                    if id == "upper" {
                        assert!(row["missing"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|v| v == "elevation"));
                    }
                    let partial = need["result"]["levels"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|v| v["level_id"] == id)
                        .unwrap();
                    assert_eq!(
                        partial["registration"]["insertion_datum_origin"],
                        "adjustable_default_project_origin"
                    );
                    assert_eq!(partial["registration"]["world_anchor_xy_mm"], json!([0, 0]));
                    assert_eq!(
                        partial["registration"]["model_declared_insertion_datum"],
                        false
                    );
                }
            }
            if actual_turn == 3 {
                if continued {
                    let obs = f["observations"].as_array().unwrap();
                    let prior = obs
                        .iter()
                        .find(|o| o["status"] == "continued_source_task")
                        .expect("new segment must retain prior accounting");
                    assert_eq!(prior["prior_reported_tokens"], 390);
                    assert_eq!(prior["prior_provider_attempts"], 3);
                    assert_eq!(prior["automatic_replay_authorized"], false);
                    for kind in ["geometry", "visual"] {
                        assert!(obs.iter().any(|o| o["status"] == "cad_region_observed"
                            && o["result"]["kind"] == kind
                            && o["retained_from_completed_source_segment"] == true));
                    }
                    let old = builder_crop.lock().unwrap().clone().unwrap();
                    assert!(
                        source_uris(&req).contains(&old.as_str()),
                        "actual retained crop bytes absent"
                    );
                }
                assert!(
                    !builder_run_root.join("floor-01").exists(),
                    "extra actual source crop must still precede native floor generation"
                );
                assert!(!native_checkpoint_exists(&builder_run_root));
                assert!(f["observations"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(
                        |o| o["status"] == "cad_region_observed" && o["result"]["kind"] == "visual"
                    ));
            }
            if turn == 7 {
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
            if turn == 4 {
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
                    let line = observed["result"]["rows"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|r| r["row"]["curve"]["kind"] == "line")
                        .unwrap();
                    let a = &line["row"]["curve"]["start"];
                    let b = &line["row"]["curve"]["end"];
                    let within = |r: &Value, p: &Value| {
                        r[0].as_f64().unwrap() <= p[0].as_f64().unwrap()
                            && r[2].as_f64().unwrap() >= p[0].as_f64().unwrap()
                            && r[1].as_f64().unwrap() <= p[1].as_f64().unwrap()
                            && r[3].as_f64().unwrap() >= p[1].as_f64().unwrap()
                    };
                    let area = |r: &Value| {
                        (r[2].as_f64().unwrap() - r[0].as_f64().unwrap())
                            * (r[3].as_f64().unwrap() - r[1].as_f64().unwrap())
                    };
                    let full = &f["cad_drawing"]["presentation_bounds_xy"];
                    let candidate=f["cad_drawing"]["navigation_regions"].as_array().unwrap().iter().map(|v|&v["region_xy"]).find(|r|within(r,a)&&within(r,b)&&area(r)<area(full)).expect("actual narrower native candidate containing both observed line endpoints");
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"visual","region_xy":candidate}})
                }
                2 => {
                    let visual = f["observations"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|o| {
                            o["status"] == "cad_region_observed" && o["result"]["kind"] == "visual"
                        })
                        .unwrap();
                    let uri = if continued {
                        builder_crop.lock().unwrap().clone().unwrap()
                    } else {
                        source_uris(&req).last().unwrap().to_string()
                    };
                    *builder_crop.lock().unwrap() = Some(uri);
                    let plan_ref = json!({"kind":"cad_region","receipt_id":visual["receipt_id"]});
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
                    let levels=[("ground",0,"floor-a",start,end,0),("upper",3000,"floor-b",end,start,0)].iter().map(|(id,z,group,point,landmark,rotation)|json!({"level_id":id,"elevation_mm":z,"elevation_basis":"adjustable_assumption","plan_reference":plan_ref,"group":group,"registration":{"anchor_id":"nominal-common-axis","source_anchor_xy":[point[0],point[1]],"world_anchor_xy_mm":[3125,-250],"rotation_degrees":rotation,"mm_per_source_unit":1,"basis":"source_referenced","references":[reference],"direction_landmark":{"source_point_xy":[landmark[0],landmark[1]],"expected_world_direction_xy":direction,"references":[reference]}}})).collect::<Vec<_>>();
                    let mut levels = levels;
                    // Ground has a real visual plan crop, but no defensible raw
                    // source point/angle/scale. Explicitly choose the shared
                    // nominal modeling datum without claiming measured registration.
                    levels[0]["registration"] = json!({"anchor_id":"nominal-common-axis","world_anchor_xy_mm":[3125,-250],"basis":"adjustable_assumption"});
                    json!({"type":"level_schedule","subject":"building","subject_references":[plan_ref],"levels":levels})
                }
                _ => {
                    let chosen = builder_crop.lock().unwrap().clone().unwrap();
                    assert_eq!(source_uris(&req).len(), 2);
                    assert!(
                        source_uris(&req).contains(&chosen.as_str()),
                        "exact schedule-selected crop bytes absent from floor builder"
                    );
                    let (group, z) = if turn == 3 {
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
                    let workflow = f["workflow_rule"].as_str().unwrap();
                    assert!(
                        workflow.contains("component_layout with finish_if_prepared=true now")
                            && workflow.contains("Do not wait for perfect evidence")
                    );
                    assert!(f["scope"]
                        .as_str()
                        .unwrap()
                        .starts_with("Current floor only."));
                    assert!(f["reply_contract"]["inline_finish_explanation"]
                        .as_str()
                        .unwrap()
                        .contains("not the finished building"));
                    assert_eq!(
                        f["floor_stage_context"]["previous_stage_summary"]["accepted_groups"]
                            .as_array()
                            .unwrap()
                            .len(),
                        usize::from(turn > 3)
                    );
                    assert!(f["offers"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|o| o["tool"] == "component_layout"));
                    if turn == 3 {
                        let r = &f["floor_stage_context"]["registration"];
                        assert_eq!(r["execution_basis"], "adjustable_assumption");
                        assert_eq!(r["world_anchor_xy_mm"], json!([3125, -250]));
                        assert!(r["source_anchor_xy"].is_null());
                        assert!(r["mm_per_source_unit"].is_null());
                        assert_eq!(r["scale_verified"], false);
                        assert_eq!(r["native_source_point_matched"], false);
                        json!({"type":"call","tool":"component_layout","arguments":layout(group,0),"finish_if_prepared":true})
                    } else if turn == 5 {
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
        for i in 0..3 {
            let (socket, _) = supervisor.accept().unwrap();
            let req = request(&socket);
            let f = frame(&req);
            assert_eq!(f["original_task"], user);
            assert_eq!(images(&req), 3);
            let chosen = review_crop.lock().unwrap().clone().unwrap();
            assert!(
                source_uris(&req).contains(&chosen.as_str()),
                "exact schedule-selected crop bytes absent from actual independent supervisor"
            );
            let summary = &f["current_document_summary"];
            assert_eq!(summary["occurrence_count"], (i.min(1) + 1) * 6);
            if i == 2 {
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
            let observation = if i == 0 {
                assert!(
                    plan.is_null() || plan["source_anchor_px"].is_null(),
                    "unknown physical anchor must not invent source pixel location"
                );
                comparison["source_observations"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|o| o["source_kind"] == "source_regional_visual_zoom")
                    .unwrap()["id"]
                    .clone()
            } else {
                assert_eq!(plan["physical_alignment_verified"], false);
                plan["source_observation_id"].clone()
            };
            let zone = comparison["native_zones"]
                .as_array()
                .unwrap()
                .iter()
                .find(|z| z["group"] == if i == 0 { "floor-a" } else { "floor-b" })
                .unwrap();
            if i == 1 {
                respond(
                    socket,
                    json!({"decision":"revise","deviations":["Current upper floor concept needs locally wider opening"],"local_corrections":["Only on the current upper floor, reduce the left side rectangular wall X dimension to 75 mm, preserve the earlier floor and original shared definition."],"user_question":null}),
                    "supervisor-fixture",
                );
                continue;
            }
            respond(
                socket,
                json!({"decision":"accept","deviations":[],"local_corrections":[],"user_question":null,"evidence_comparisons":[{"source_observation_id":observation,"source_view":"plan","native_view":"top","native_zone_id":zone["id"],"feature":"anchor_registration","basis":"adjustable_assumption","finding":"unknown","detail":"Actual source and native panels are registered nominally only; synthetic line/circle cannot verify physical building alignment.","source_claim_index":null,"source_level_index":null}]}),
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
    let run_root = root.join("run");
    let prior_root = root.join("prior");
    let (status, old_facts) = if continued {
        let mut prior_run =
            EmbeddedDesktopAgentRun::start(&config, &grant, &opts, &prior_root, user).unwrap();
        let old_status = poll_terminal(&mut prior_run);
        fs::write(
            root.join("prior-status.json"),
            serde_json::to_vec_pretty(&old_status).unwrap(),
        )
        .unwrap();
        let complete = read(&prior_root.join("professional/complete.json"));
        let schedule = read(&prior_root.join("professional/schedule.json"));
        assert_eq!(complete["state"], "schedule_not_ready", "{complete}");
        assert_eq!(complete["reported_tokens"], 390);
        assert_eq!(complete["token_usage_complete"], true);
        assert_eq!(complete["actual_geometry_generated"], false);
        assert_eq!(
            complete["progressive_floor_workflow"]["accepted_floors"],
            json!([])
        );
        assert!(complete["latest_verified_native"].is_null());
        assert!(!native_checkpoint_exists(&prior_root));
        assert_eq!(hash(&drawing), drawing_sha);
        let receipts = schedule["provider_report"]["provider_http_receipts"]
            .as_array()
            .unwrap();
        assert_eq!(receipts.len(), 3);
        for (i, r) in receipts.iter().enumerate() {
            assert_eq!(r["state"], "valid_reply");
            assert_eq!(r["reported_usage"]["total_tokens"], 130);
            assert_eq!(r["remaining_token_budget_before"], 100000 - 130 * i);
        }
        let saved = fingerprint(&prior_root);
        let request = tomoai_core::source_schedule_resume::SourceScheduleResumeRequest {
            prior_root: prior_root.clone(),
            prior_complete_sha256: hash(&prior_root.join("professional/complete.json")),
            prior_schedule_sha256: hash(&prior_root.join("professional/schedule.json")),
            prior_contract_sha256: hash(&prior_root.join("professional/resume-contract.json")),
            source: drawing.clone(),
            source_sha256: drawing_sha.clone(),
            prompt_sha256: Sha256::digest(user.as_bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
            native: config.native.clone(),
            native_sha256: config.native_sha.clone(),
            curl: config.curl.clone(),
            curl_sha256: config.curl_sha.clone(),
            provider: config.provider.name().into(),
            provider_local_port: Some(builder_port),
            model: config.model.clone(),
            supervisor_provider: CompatibleProvider::Local {
                port: supervisor_port,
            }
            .name()
            .into(),
            supervisor_local_port: Some(supervisor_port),
            supervisor_model: "supervisor-fixture".into(),
            supervisor_vision_documentation: None,
            logical_output_token_ceiling: Some(4000),
            operator_unit_assumption: Some("mm".into()),
            total_token_budget: 100000,
            time_budget_seconds: 10800,
            max_rounds: 16,
        };
        assert!(EmbeddedDesktopAgentRun::start_continued(
            &config,
            &grant,
            &opts,
            &root.join("not-authorized"),
            user,
            &request,
            false
        )
        .is_err());
        let mut resumed = EmbeddedDesktopAgentRun::start_continued(
            &config, &grant, &opts, &run_root, user, &request, true,
        )
        .unwrap();
        let status = poll_terminal(&mut resumed);
        assert_eq!(fingerprint(&prior_root), saved, "prior run bytes changed");
        assert_eq!(hash(&drawing), drawing_sha);
        (status, Some((complete, schedule)))
    } else {
        let mut run =
            EmbeddedDesktopAgentRun::start(&config, &grant, &opts, &run_root, user).unwrap();
        (poll_terminal(&mut run), None)
    };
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
    assert_eq!(status["occurrence_count"], 12);
    assert_eq!(status["reported_tokens"], 1560);
    assert_eq!(status["actual_remote_model_calls"], 0);
    assert_eq!(status["provider_boundary_attempts"], 12);
    let proof = read(&run_root.join("professional/complete.json"));
    let schedule = read(&run_root.join("professional/schedule.json"));
    assert_eq!(schedule["actual_geometry_generated"], false);
    assert_eq!(schedule["project_write_authorized"], false);
    assert_eq!(schedule["source_unchanged"], true);
    assert_eq!(schedule["level_schedule"]["concept_execution_ready"], true);
    assert_eq!(
        schedule["level_schedule"]["ready_for_progressive_floor_stages"],
        false
    );
    assert_eq!(schedule["level_schedule"]["survey_verified"], false);
    let report = &schedule["provider_report"];
    assert_eq!(report["actual_geometry_generated"], false);
    assert!(report["native_draft"].is_null());
    assert!(report["prepared_draft"].is_null());
    assert_eq!(report["token_usage_complete"], true);
    assert_eq!(
        report["total_reported_tokens"],
        if continued { 130 } else { 520 }
    );
    let receipts = report["provider_http_receipts"].as_array().unwrap();
    assert_eq!(receipts.len(), if continued { 1 } else { 4 });
    let mut unique = std::collections::BTreeSet::new();
    if let Some((prior, old_schedule)) = &old_facts {
        let c = &proof["source_continuation"];
        assert_eq!(c["prior_reported_tokens"], 390);
        assert_eq!(c["prior_provider_attempts"], 3);
        assert_eq!(c["remaining_tokens_at_start"], 99610);
        let elapsed = prior["elapsed_ms"].as_u64().unwrap();
        assert_eq!(c["prior_elapsed_ms"], elapsed);
        assert_eq!(
            c["remaining_time_seconds_at_start"],
            10800 - (elapsed + 999) / 1000
        );
        assert_eq!(
            proof["elapsed_ms"].as_u64().unwrap() + 1
                >= elapsed + proof["new_segment_elapsed_ms"].as_u64().unwrap(),
            true
        );
        assert_eq!(status["new_segment_reported_tokens"], 1170);
        assert_eq!(status["prior_provider_boundary_attempts"], 3);
        assert_eq!(status["new_segment_provider_boundary_attempts"], 9);
        assert_eq!(
            schedule["source_continuation"]["original_source_projection_replayed"],
            false
        );
        for r in old_schedule["provider_report"]["provider_http_receipts"]
            .as_array()
            .unwrap()
        {
            assert!(unique.insert(r["request_sha256"].as_str().unwrap()));
        }
    }
    for (i, r) in receipts.iter().enumerate() {
        assert_eq!(r["state"], "valid_reply");
        assert_eq!(r["reported_usage"]["total_tokens"], 130);
        assert_eq!(
            r["remaining_token_budget_before"],
            100000 - 130 * i - if continued { 390 } else { 0 }
        );
        assert!(unique.insert(r["request_sha256"].as_str().unwrap()));
    }
    assert_eq!(report["automatic_replay_authorized"], false);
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
    assert_eq!(second["cross_floor_definition_reuse_verified"], true);
    let revise_upper = true;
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
        assert_eq!(cache["reused_initial_image_count"], 2);
        assert_eq!(cache["fresh_native_regional_query_session"], true);
        let scheduled = read(&run_root.join("professional/schedule.json"));
        let level = &scheduled["level_schedule"]["levels"][0];
        let reference = &level["plan_reference"];
        assert_eq!(reference["observation_kind"], "visual");
        let retained = scheduled["local_query_images"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["native_png_sha256"] == reference["native_png_sha256"])
            .unwrap();
        let crop = Path::new(retained["transport_path"].as_str().unwrap());
        assert_eq!(hash(crop), retained["transport_sha256"]);
        assert_eq!(
            source_data_uri(&fs::read(crop).unwrap()),
            chosen_crop.lock().unwrap().clone().unwrap()
        );
        assert_eq!(
            cache["image_sha256"],
            json!([
                scheduled["local_source_images"][0]["sha256"],
                retained["transport_sha256"]
            ])
        );
        assert_eq!(
            cache["selected_visual_scope"]["selected_tight_crop_count"],
            1
        );
        assert_eq!(cache["selected_visual_scope"]["actual_image_count"], 2);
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
        if n == 1 {
            assert_eq!(registration["source_mapping_available"], false);
            assert_eq!(registration["execution_basis"], "adjustable_assumption");
            assert_eq!(registration["measurement_verified"], false);
        }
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
        "unknown"
    );
    assert_eq!(
        levels[1]["registration"]["direction_advisory"]["state"],
        "nominal_direction_conflict"
    );
    assert_eq!(
        levels[0]["registration"]["execution_basis"],
        "adjustable_assumption"
    );
    assert_eq!(levels[0]["registration"]["scale_verified"], false);
    assert_eq!(
        levels[0]["registration"]["native_source_point_matched"],
        false
    );
    assert!(levels[0]["registration"]["source_anchor_xy"].is_null());
    assert_eq!(levels[0]["survey_verified"], false);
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
