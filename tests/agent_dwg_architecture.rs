//! Real local compatible protocol + native projection/region queries + native component draft.
//! The fixed replies are generic synthetic fixture decisions, not a building inference benchmark.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    time::Duration,
};
use tomoai_core::agent_provider::compatible::{
    CancelToken, CompatibleConfig, CompatibleHost, CompatibleProvider,
};
fn hash(p: &Path) -> String {
    Sha256::digest(fs::read(p).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn base64(b: &[u8]) -> String {
    let chars = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::new();
    for c in b.chunks(3) {
        let n = ((c[0] as usize) << 16)
            | ((c.get(1).copied().unwrap_or(0) as usize) << 8)
            | (c.get(2).copied().unwrap_or(0) as usize);
        o.push(chars[(n >> 18) & 63] as char);
        o.push(chars[(n >> 12) & 63] as char);
        o.push(if c.len() > 1 {
            chars[(n >> 6) & 63] as char
        } else {
            '='
        });
        o.push(if c.len() > 2 {
            chars[n & 63] as char
        } else {
            '='
        });
    }
    o
}
#[test]
#[ignore = "actual pinned local native DWG projection and compatible protocol; no remote provider"]
fn actual_dwg_architectural_agent_visual_region_and_native_building() {
    run_cad_fixture(false, false);
}
#[test]
#[ignore = "actual pinned local native DWG projection and compatible protocol; no remote provider"]
fn actual_dwg_layout_metadata_correction_query_and_native() {
    run_cad_fixture(true, false);
}
#[test]
#[ignore = "actual local CAD level schedule before any geometry; no remote provider"]
fn actual_dwg_level_schedule_before_native_geometry() {
    run_cad_fixture(false, true);
}
fn run_cad_fixture(repair: bool, schedule: bool) {
    let path = |k| PathBuf::from(std::env::var_os(k).expect(k));
    let native = path("TOMOAI_CAD_ARCH_NATIVE");
    let source = path("TOMOAI_CAD_ARCH_SYNTHETIC_DWG");
    let curl = path("TOMOAI_COMPAT_CURL");
    let source_sha = hash(&source);
    let native_sha = hash(&native);
    assert_eq!(
        source_sha,
        "d746c7638a1a2ccae71479447c39c4e07dad5590636255d38fead2722b418725"
    );
    let root = std::env::temp_dir().join(format!(
        "tomoai-cad-architecture-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let cfg = CompatibleConfig::new(
        CompatibleProvider::Local { port },
        "cad-architecture-fixture",
        None,
        120,
    )
    .unwrap()
    .with_non_streaming()
    .with_max_task_tokens(150000)
    .unwrap()
    .with_max_output_tokens(1000)
    .unwrap()
    .with_max_context_bytes(262144)
    .unwrap();
    let mut host =
        CompatibleHost::new(cfg, curl.clone(), hash(&curl), true, CancelToken::default()).unwrap();
    let refused = host.run_local_dwg_architecture_agent(
        "帮我建模",
        &source,
        &source_sha,
        None,
        &native,
        &native_sha,
        &root,
        false,
        false,
        true,
    );
    assert_eq!(refused["provider_boundary_attempts"], 0);
    assert!(!root.exists());
    let shared = root.clone();
    let source_path = source.clone();
    let turns = if schedule {
        2
    } else if repair {
        3
    } else {
        4
    };
    let server = std::thread::spawn(move || {
        for turn in 0..turns {
            let (mut s, _) = listener.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
            let mut reader = BufReader::new(&s);
            let mut len = 0;
            loop {
                let mut line = String::new();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                if let Some((k, v)) = line.split_once(':') {
                    if k.eq_ignore_ascii_case("content-length") {
                        len = v.trim().parse().unwrap();
                    }
                }
            }
            let mut body = vec![0; len];
            reader.read_exact(&mut body).unwrap();
            drop(reader);
            let progress = progress_records(&shared);
            let pending = progress.last().unwrap();
            assert_eq!(pending["event"], "provider_started");
            assert_eq!(pending["data"]["turn"], turn + 1);
            assert_eq!(pending["data"]["state"], "in_flight_unknown");
            assert_eq!(pending["data"]["reported_usage"], Value::Null);
            if turn > 0 {
                assert!(progress.iter().any(|v| v["event"] == "provider_finished"
                    && v["data"]["turn"] == turn
                    && v["data"]["receipt"]["state"] == "valid_reply"));
                if !repair || turn > 1 {
                    assert!(progress.iter().any(|v| v["event"] == "tool_finished"
                        && v["data"]["response"]
                            .as_str()
                            .is_some_and(|s| s.contains("tomoai.cad-region-evidence/1"))));
                }
            }
            let req: Value = serde_json::from_slice(&body).unwrap();
            let content = req["messages"][1]["content"].as_array().unwrap();
            let frame: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(frame["original"], "帮我建模");
            assert_eq!(frame["cad_drawing"]["source_units"], "Unitless");
            let workflow = frame["workflow_rule"].as_str().unwrap();
            if schedule {
                assert!(workflow.contains("no building geometry yet"));
                assert!(frame["offers"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|o| o["tool"] == "cad_region"));
            } else {
                assert!(
                    workflow.contains("plan, elevation and section")
                        && workflow.contains("matching geometric span")
                );
                assert!(workflow.contains("printed scale alone does not determine CAD units"));
                assert!(
                    workflow.contains("differing facade")
                        && workflow.contains("separate comparison")
                );
                assert!(frame["reply_contract"]["inline_finish_explanation"]
                    .as_str()
                    .unwrap()
                    .contains("No native screenshot exists"));
            }

            assert!(frame["cad_drawing"]["model_scale_assumption_required"] == true);
            assert_eq!(frame["cad_drawing"]["admitted_exact_rows"], 2);
            assert_eq!(frame["cad_drawing"]["omitted_exact_rows"], 4);
            assert_eq!(
                frame["cad_drawing"]["presentation"]["decoded_annotation_count"],
                1
            );
            assert!(
                !String::from_utf8_lossy(&body).contains(&base64(&fs::read(&source_path).unwrap()))
            );
            assert!(!String::from_utf8_lossy(&body)
                .contains(&source_path.to_string_lossy().replace('\\', "\\\\")));
            let images = content
                .iter()
                .filter(|x| x["type"] == "image_url")
                .collect::<Vec<_>>();
            let initial = frame["cad_drawing"]["images"].as_array().unwrap();
            assert!(!initial.is_empty());
            assert_eq!(
                images.len(),
                initial.len() + usize::from(!repair && !schedule && turn > 0)
            );
            if !repair && !schedule && turn > 0 {
                let candidates = [
                    shared.join("projections/query-001.transport.png"),
                    shared.join("projections/query-001.png"),
                ];
                let zoom = candidates.iter().find(|p| p.is_file()).unwrap();
                assert_eq!(
                    images.last().unwrap()["image_url"]["url"],
                    format!("data:image/png;base64,{}", base64(&fs::read(zoom).unwrap()))
                );
            }
            let mut region = frame["cad_drawing"]["presentation_bounds_xy"].clone();
            if turn == 0 {
                let x0 = region[0].as_f64().unwrap();
                let x1 = region[2].as_f64().unwrap();
                region[2] = json!((x0 + x1) / 2.0);
            }
            let decision = if schedule {
                if turn == 0 {
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"source_curves","region_xy":frame["cad_drawing"]["presentation_bounds_xy"],"limit":8}})
                } else {
                    let observed = frame["observations"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|o| {
                            o["status"] == "cad_region_observed"
                                && o["result"]["kind"] == "source_evidence"
                        })
                        .unwrap();
                    let (idx, line) = observed["result"]["rows"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .enumerate()
                        .find(|(_, r)| r["source_local_curve"]["kind"] == "line")
                        .unwrap();
                    assert!(line["source_handle_path_hex"]
                        .as_array()
                        .is_some_and(|p| !p.is_empty()));
                    assert_eq!(
                        observed["result"]["native_dimension_measurements_decoded"],
                        false
                    );
                    let point = &line["source_local_curve"]["start"];
                    let reference = json!({"kind":"cad_region","receipt_id":observed["receipt_id"],"row_index":idx+1});
                    // Synthetic repeated plan intent, never a claim the drawing has two floors.
                    let levels=[("ground",0,"floor-a"),("upper",3000,"floor-b")].iter().map(|(id,z,group)|json!({"level_id":id,"elevation_mm":z,"elevation_basis":"adjustable_assumption","plan_reference":{"kind":"initial_image","image_index":1},"group":group,"registration":{"anchor_id":"same-observed-line-point","source_anchor_xy":[point[0],point[1]],"world_anchor_xy_mm":[0,0],"rotation_degrees":0,"mm_per_source_unit":1,"basis":"source_referenced","references":[reference]}})).collect::<Vec<_>>();
                    json!({"type":"level_schedule","subject":"building","subject_references":[{"kind":"initial_image","image_index":1}],"levels":levels})
                }
            } else if repair {
                let part = |key: &str, role: &str, origin, size| json!({"key":key,"role":role,"material":"stone","shape":{"kind":"rect_prism","origin_mm":origin,"size_mm":size},"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Generic nominal 1 mm/source unit, adjustable; no survey."});
                let mut layout = json!({"building_key":"generic-room","evidence":{"kind":"explicit_concept"},"materials":[{"key":"stone","rgb":[170,160,150]}],"prototypes":[{"key":"room","extent_mm":[4000,3000,3000],"parts":[part("deck","floor",[0,0,0],[4000,3000,250]),part("west","wall",[0,0,250],[250,3000,2500]),part("east","wall",[3750,0,250],[250,3000,2500]),part("roof","roof",[0,0,2750],[4000,3000,250])],"protected_voids":[]}],"instances":[{"key":"room-1","prototype":"room","group":"room","origin_mm":[0,0,0]}]});
                match turn {
                    0 => {
                        layout["units"] = json!("m");
                        json!({"tool":"analytic_component_layout","arguments":layout,"finish_if_prepared":true})
                    }
                    1 => {
                        let obs = frame["observations"].as_array().unwrap().last().unwrap();
                        assert_eq!(obs["status"], "rejected");
                        assert!(obs["message"]
                            .as_str()
                            .unwrap()
                            .contains("arguments.units must equal"));
                        assert!(frame["offers"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|v| v["tool"] == "cad_region"));
                        json!({"type":"call","tool":"cad_region","arguments":{"kind":"annotations","region_xy":region,"limit":8},"finish_if_prepared":true})
                    }
                    _ => {
                        let obs = frame["observations"].as_array().unwrap().last().unwrap();
                        assert_eq!(obs["status"], "cad_region_observed");
                        assert_eq!(obs["result"]["returned"], 1);
                        layout["finish_if_prepared"] = json!(true);
                        json!({"tool":"analytic_component_layout","arguments":layout,"finish_if_prepared":true})
                    }
                }
            } else if turn < 3 {
                let kind = ["visual", "annotations", "geometry"][turn];
                if turn == 2 {
                    let row = frame["observations"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|o| {
                            o["status"] == "cad_region_observed"
                                && o["result"]["kind"] == "annotations"
                        })
                        .unwrap();
                    assert_eq!(row["result"]["returned"], 1);
                    assert!(row["result"]["rows"][0]["text"]
                        .as_str()
                        .is_some_and(|x| !x.is_empty()));
                }
                json!({"type":"call","tool":"cad_region","arguments":{"kind":kind,"region_xy":region,"limit":8}})
            } else {
                let row = frame["observations"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|o| {
                        o["status"] == "cad_region_observed" && o["result"]["kind"] == "geometry"
                    })
                    .unwrap();
                assert_eq!(row["result"]["returned"], 2);
                assert!(row["result"]["rows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|r| r["row"]["curve"]["kind"] == "line"));
                let part = |key: &str, role: &str, origin, size| json!({"key":key,"role":role,"material":"stone","rect":{"origin_mm":origin,"size_mm":size},"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Generic test concept from the source drawing presentation; use nominal 1 mm/source unit, not measured. Plan relationship only."});
                let layout = json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"generic-room","evidence":{"kind":"explicit_concept"},"materials":[{"key":"stone","rgb":[170,160,150]}],"prototypes":[{"key":"room","extent_mm":[4000,3000,3000],"parts":[part("deck","floor",[0,0,0],[4000,3000,250]),part("west","wall",[0,0,250],[250,3000,2500]),part("east","wall",[3750,0,250],[250,3000,2500]),part("roof","roof",[0,0,2750],[4000,3000,250])],"protected_voids":[]}],"instances":[{"key":"room-1","prototype":"room","group":"room","origin_mm":[0,0,0]}]});
                assert_eq!(
                    frame["architectural_intent_schema"]["properties"]["levels"]["type"],
                    "array"
                );
                let (line_idx, line) = row["result"]["rows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .enumerate()
                    .find(|(_, r)| r["row"]["curve"]["kind"] == "line")
                    .unwrap();
                let point = &line["row"]["curve"]["start"];
                let reference = json!({"kind":"cad_region","receipt_id":row["receipt_id"],"row_index":line_idx+1});
                let image = json!({"kind":"initial_image","image_index":1});
                let intent = json!({"claims":[{"category":"view_role","basis":"source_referenced","note":"Fixture interprets this source projection as a plan; semantic role unverified.","detail":{"view_role":"plan"},"references":[image]},
                    {"category":"scale_anchor","basis":"adjustable_assumption","note":"Use nominal scale, not certified measurement.","references":[reference]},
                    {"category":"opening","basis":"source_referenced","note":"Intent cites a missing observation and must be downgraded.","references":[{"kind":"cad_region","receipt_id":99999}],"targets":[{"prototype":"room","part":"west"}]}],
                    "levels":[{"level_id":"ground","elevation_mm":0,"elevation_basis":"adjustable_assumption","plan_reference":image,"group":"room","registration":{"anchor_id":"observed-line-end","source_anchor_xy":[point[0],point[1]],"world_anchor_xy_mm":[0,0],"rotation_degrees":0,"mm_per_source_unit":1,"basis":"source_referenced","references":[reference]}}]});
                json!({"type":"call","tool":"component_layout","arguments":layout,"finish_if_prepared":true,"architectural_intent":intent})
            };
            let body=json!({"object":"chat.completion","id":format!("fixture-{turn}"),"model":"cad-architecture-fixture","choices":[{"index":0,"message":{"role":"assistant","content":decision.to_string()},"finish_reason":"stop"}],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}}).to_string();
            write!(s,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        }
    });
    if schedule {
        let r = host.run_local_dwg_level_schedule(
            "帮我建模",
            &source,
            &source_sha,
            None,
            &native,
            &native_sha,
            &root,
            true,
            true,
        );
        assert_eq!(r["state"], "architectural_level_schedule_reviewed", "{r}");
        assert_eq!(r["actual_geometry_generated"], false);
        assert_eq!(r["provider_report"]["actual_remote_model_calls"], 0);
        let l = &r["level_schedule"];
        assert_eq!(l["ready_for_progressive_floor_stages"], true);
        assert_eq!(l["summary"]["level_count"], 2);
        assert_eq!(l["summary"]["levels_with_actual_raw_point_match"], 2);
        assert_eq!(
            l["levels"][1]["registration"]["common_nominal_world_anchor_consistent"],
            true
        );
        assert_eq!(
            l["levels"][1]["registration"]["shared_physical_point_verified"],
            false
        );
        assert_eq!(l["summary"]["native_floor_stage_verified"], false);
        assert_eq!(
            l["levels"][1]["group_binding"]["group_exists_in_plan"],
            false
        );
        assert_eq!(hash(&source), source_sha);
        assert!(!root.join("draft").exists());
        assert!(progress_records(&root)
            .iter()
            .all(|r| r["event"] != "native_started"));
        server.join().unwrap();
        println!(
            "Actual native source level schedule no geometry: {}",
            root.display()
        );
        return;
    }
    let r = host.run_local_dwg_architecture_agent(
        "帮我建模",
        &source,
        &source_sha,
        None,
        &native,
        &native_sha,
        &root,
        true,
        true,
        true,
    );
    assert_eq!(r["state"], "isolated_native_architectural_concept", "{r}");
    assert_eq!(r["actual_geometry_generated"], true);
    assert_eq!(r["source_unchanged"], true);
    assert_eq!(r["survey_verified"], false);
    assert_eq!(r["native_report"]["actual_remote_model_calls"], 0);
    assert_eq!(r["native_report"]["provider_boundary_attempts"], turns);
    assert_eq!(r["native_report"]["total_reported_tokens"], turns * 130);
    let ledger = &r["native_report"]["native_draft"]["binding"]["source_evidence"]
        ["architectural_intent_ledger"];
    assert_eq!(ledger["schema"], "tomoai.architectural-intent-ledger/1");
    assert_eq!(ledger["source_sha256"], source_sha);
    assert_eq!(ledger["visual_likeness_verified"], false);
    if !repair {
        assert_eq!(ledger["claims"][0]["effective_basis"], "source_referenced");
        assert_eq!(ledger["claims"][0]["reference_integrity_verified"], true);
        assert_eq!(ledger["claims"][2]["effective_basis"], "unknown");
        assert_eq!(ledger["claims"][2]["unresolved_reference_count"], 1);
        assert_eq!(
            ledger["levels"][0]["registration"]["native_source_point_matched"],
            true
        );
        assert_eq!(
            ledger["levels"][0]["registration"]["shared_physical_point_verified"],
            false
        );
        assert_eq!(
            ledger["levels"][0]["group_binding"]["all_origins_match_nominal_elevation"],
            true
        );
        assert_eq!(
            ledger["level_summary"]["missing_common_anchor_registration"],
            true
        );
    } else {
        assert_eq!(ledger["state"], "unbound_concept");
    }
    if repair {
        let events = r["native_report"]["mcp_journal"]["events"]
            .as_array()
            .unwrap();
        assert!(events
            .iter()
            .any(|e| e["event"] == "cad_region_inline_finish_ignored"));
        let normalized = events
            .iter()
            .find(|e| e["event"] == "layout_protocol_metadata_normalized")
            .unwrap();
        assert_eq!(
            normalized["fields"],
            json!([
                "redundant nested finish_if_prepared",
                "schema",
                "destination",
                "units"
            ])
        );
        assert_eq!(normalized["geometry_dimensions_changed"], false);
    }
    assert_eq!(
        r["native_report"]["native_draft"]["actual_occurrence_bounds_checked"],
        4
    );
    assert!(root.join("draft/document/master.checkpoint.json").is_file());
    assert_eq!(hash(&source), source_sha);
    let progress = progress_records(&root);
    assert_eq!(
        progress
            .iter()
            .filter(|r| r["event"] == "provider_finished")
            .count(),
        turns
    );
    assert_eq!(progress.last().unwrap()["event"], "run_finished");
    assert_eq!(
        progress.last().unwrap()["data"]["total_reported_tokens"],
        turns * 130
    );
    assert_eq!(
        progress.last().unwrap()["data"]["actual_geometry_generated"],
        true
    );
    server.join().unwrap();
    println!(
        "Actual native DWG region visual concept: {}",
        root.display()
    );
}

fn progress_records(root: &Path) -> Vec<Value> {
    let mut paths = fs::read_dir(root.join("turn-progress"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|v| v == "json"))
        .collect::<Vec<_>>();
    paths.sort();
    paths
        .iter()
        .map(|p| serde_json::from_slice(&fs::read(p).unwrap()).unwrap())
        .collect()
}

#[test]
#[ignore = "child entry for actual interruption witness"]
fn interruption_child() {
    let Some(root) = std::env::var_os("TOMOAI_TEST_INTERRUPTION_ROOT") else {
        return;
    };
    let root = PathBuf::from(root);
    let port = std::env::var("TOMOAI_TEST_INTERRUPTION_PORT")
        .unwrap()
        .parse()
        .unwrap();
    let curl = PathBuf::from(std::env::var_os("TOMOAI_COMPAT_CURL").unwrap());
    let cfg = CompatibleConfig::new(
        CompatibleProvider::Local { port },
        "interruption-fixture",
        None,
        60,
    )
    .unwrap()
    .with_non_streaming();
    let prompt = "请做一个可编辑的概念模型。设计一个虚构火车站入口，便于调整。";
    let mut host =
        CompatibleHost::new(cfg, curl.clone(), hash(&curl), true, CancelToken::default()).unwrap();
    host.enable_turn_progress(&root.join("turn-progress"), prompt)
        .unwrap();
    let _ = host.run(prompt);
}

#[test]
#[ignore = "real child process + localhost provider interruption, no remote model"]
fn actual_interruption_retains_completed_and_pending_turn() {
    let root = std::env::temp_dir().join(format!(
        "tomoai-turn-interrupt-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "interruption_child", "--ignored", "--nocapture"])
        .env("TOMOAI_TEST_INTERRUPTION_ROOT", &root)
        .env(
            "TOMOAI_TEST_INTERRUPTION_PORT",
            listener.local_addr().unwrap().port().to_string(),
        )
        .spawn()
        .unwrap();
    let test = (|| {
        for turn in 1..=2 {
            let start = std::time::Instant::now();
            let mut stream = loop {
                match listener.accept() {
                    Ok((s, _)) => break s,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && start.elapsed() < Duration::from_secs(30) =>
                    {
                        std::thread::sleep(Duration::from_millis(20))
                    }
                    Err(e) => panic!("provider not received: {e}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(30)))
                .unwrap();
            let mut reader = BufReader::new(&stream);
            let mut len = 0;
            loop {
                let mut line = String::new();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                if let Some((k, v)) = line.split_once(':') {
                    if k.eq_ignore_ascii_case("content-length") {
                        len = v.trim().parse().unwrap();
                    }
                }
            }
            let mut body = vec![0; len];
            reader.read_exact(&mut body).unwrap();
            drop(reader);
            let records = progress_records(&root);
            assert_eq!(records.last().unwrap()["event"], "provider_started");
            assert_eq!(records.last().unwrap()["data"]["turn"], turn);
            assert_eq!(
                records.last().unwrap()["data"]["reported_usage"],
                Value::Null
            );
            if turn == 1 {
                // Actual complete response whose intentionally malformed decision
                // triggers an existing bounded correction, not a replay.
                let body=json!({"object":"chat.completion","id":"first","model":"interruption-fixture","choices":[{"index":0,"message":{"role":"assistant","content":"{\"type\":\"invalid\"}"},"finish_reason":"stop"}],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}}).to_string();
                write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
            } else {
                assert!(records.iter().any(|r| r["event"] == "provider_finished"
                    && r["data"]["turn"] == 1
                    && r["data"]["total_reported_tokens"] == 130));
                child.kill().unwrap();
                assert!(!child.wait().unwrap().success());
                let cold = progress_records(&root);
                assert_eq!(cold, records);
                assert_eq!(cold.last().unwrap()["data"]["state"], "in_flight_unknown");
                assert_eq!(cold.last().unwrap()["automatic_replay_authorized"], false);
                assert!(!cold.iter().any(|r| r["event"] == "run_finished"));
            }
        }
    });
    // Ensure the actual local child is reaped even if no terminal reply.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(test));
    let _ = child.kill();
    let _ = child.wait();
    result.unwrap();
    println!("actual interrupted run progress: {}", root.display());
}
