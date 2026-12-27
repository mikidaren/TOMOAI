//! Actual public drawing title search and one native visual crop via local provider protocol.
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
fn digest(path: &Path) -> String {
    Sha256::digest(fs::read(path).unwrap())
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
#[ignore = "actual public native title query and regional image; no paid provider"]
fn actual_find_sheet_candidates_and_visual_crop() {
    let path = |k| PathBuf::from(std::env::var_os(k).expect(k));
    let old_carrier_fallback = std::env::var_os("TOMOAI_SHEET_TEST_OPTIONAL_FALLBACK").is_some();
    let native = path("TOMOAI_CAD_ARCH_NATIVE");
    let source = path("TOMOAI_PUBLIC_DWG");
    let curl = path("TOMOAI_COMPAT_CURL");
    let source_sha = digest(&source);
    let native_sha = digest(&native);
    let root = std::env::temp_dir().join(format!(
        "tomoai-cad-sheet-{}-{}",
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
        "cad-sheet-fixture",
        None,
        120,
    )
    .unwrap()
    .with_non_streaming()
    .with_max_task_tokens(150000)
    .unwrap()
    .with_max_output_tokens(4096)
    .unwrap()
    .with_max_context_bytes(1_048_576)
    .unwrap()
    .with_context_compaction_tokens(100_000)
    .unwrap();
    let mut host = CompatibleHost::new(
        cfg,
        curl.clone(),
        digest(&curl),
        true,
        CancelToken::default(),
    )
    .unwrap();
    let shared = root.clone();
    let server = std::thread::spawn(move || {
        let mut chosen_region = Value::Null;
        for turn in 0..3 {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(120)))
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
            let request: Value = serde_json::from_slice(&body).unwrap();
            let text = request["messages"][1]["content"][0]["text"]
                .as_str()
                .unwrap();
            let frame: Value = serde_json::from_str(text).unwrap();
            let observations = frame["observations"].as_array().unwrap();
            let decision = match turn {
                0 => {
                    assert!(frame["sheet_lookup_rule"].is_string());
                    // Generic local-language view-role word, no building dimensions,
                    // exact drawing region or specific level title prefilled.
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"find_sheet_candidates","text_contains":"pianta","limit":32}})
                }
                1 if old_carrier_fallback => {
                    let unavailable = observations
                        .iter()
                        .find(|o| o["status"] == "cad_region_unavailable")
                        .expect("old carrier actual optional title refusal");
                    assert!(unavailable["next"]
                        .as_str()
                        .unwrap()
                        .contains("ordinary source_annotations or visual"));
                    chosen_region = frame["cad_drawing"]["navigation_regions"]
                        .as_array()
                        .and_then(|a| a.first())
                        .map(|v| v["region_xy"].clone())
                        .unwrap_or_else(|| frame["cad_drawing"]["presentation_bounds_xy"].clone());
                    assert!(chosen_region.is_array());
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"visual","region_xy":chosen_region}})
                }
                1 => {
                    let o = observations
                        .iter()
                        .find(|o| o["result"]["sheet_search"].is_object())
                        .expect("actual title search receipt");
                    let r = &o["result"];
                    let lookup_id = o["receipt_id"].clone();
                    assert_eq!(
                        r["source_sha256"].as_str(),
                        Some(
                            digest(&std::path::PathBuf::from(
                                std::env::var_os("TOMOAI_PUBLIC_DWG").unwrap()
                            ))
                            .as_str()
                        )
                    );
                    assert!(r["rows"].as_array().unwrap().iter().all(|row| row
                        ["decoded_annotation"]["decoded_display_text"]
                        .as_str()
                        .unwrap()
                        .to_lowercase()
                        .contains("pianta")));
                    assert!(
                        r["sheet_search"]["eligible_annotation_rows_before_text_filter"]
                            .as_u64()
                            .unwrap()
                            > r["region_candidate_rows"].as_u64().unwrap()
                    );
                    let candidates = &r["sheet_search"]["candidate_evidence"];
                    assert_eq!(candidates["semantic_role_verified"], false);
                    assert_eq!(candidates["automatic_selection"], false);
                    let candidate = candidates["candidates"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|c| c["regions"].as_array().is_some_and(|x| !x.is_empty()))
                        .expect("actual title near observed navigation region");
                    let original =
                        &r["rows"][candidate["source_row_index"].as_u64().unwrap() as usize - 1];
                    assert_eq!(
                        candidate["source_handle_path_hex"],
                        original["source_handle_path_hex"]
                    );
                    assert_eq!(
                        candidate["raw_decoded_label"],
                        original["decoded_annotation"]["decoded_display_text"]
                    );
                    chosen_region = candidate["regions"][0]["suggested_crop_region_xy"].clone();
                    assert!(chosen_region.is_array());
                    fs::write(shared.join("sheet-candidate-proof.json"),serde_json::to_vec(&json!({"receipt_id":lookup_id,"region":chosen_region,"candidate":candidate,"source_rows":r["returned"],"match_count":r["region_candidate_rows"],"eligible_annotation_rows":r["sheet_search"]["eligible_annotation_rows_before_text_filter"]})).unwrap()).unwrap();
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"visual","region_xy":chosen_region}})
                }
                _ => {
                    let o = observations
                        .iter()
                        .find(|o| o["result"]["kind"] == "visual")
                        .expect("actual visual crop receipt");
                    assert_eq!(o["result"]["region_xy"], chosen_region);
                    let expected = format!(
                        "data:image/png;base64,{}",
                        base64(
                            &fs::read(shared.join(if old_carrier_fallback {
                                "projections/query-001.transport.png"
                            } else {
                                "projections/query-002.transport.png"
                            }))
                            .unwrap()
                        )
                    );
                    assert!(request["messages"][1]["content"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|i| i["image_url"]["url"].as_str() == Some(expected.as_str())));
                    let reference = json!({"kind":"cad_region","receipt_id":o["receipt_id"]});
                    json!({"type":"level_schedule","subject":"building","subject_references":[reference],"levels":[{"level_id":"fixture-level","elevation_mm":0,"elevation_basis":"adjustable_assumption","plan_reference":reference}]})
                }
            };
            let response=json!({"object":"chat.completion","id":format!("fixture-{turn}"),"model":"cad-sheet-fixture","choices":[{"index":0,"message":{"role":"assistant","content":decision.to_string()},"finish_reason":"stop"}],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}}).to_string();
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",response.len(),response).unwrap();
        }
    });
    let result = host.run_local_dwg_level_schedule(
        "Create an adjustable concept from these actual public views.",
        &source,
        &source_sha,
        None,
        &native,
        &native_sha,
        &root,
        true,
        true,
    );
    server.join().unwrap();
    assert_eq!(result["provider_report"]["provider_boundary_attempts"], 3);
    assert_eq!(
        result["provider_report"]["all_provider_responses_admitted"],
        true
    );
    assert_eq!(result["actual_geometry_generated"], false);
    assert_eq!(result["level_schedule"]["concept_execution_ready"], true);
    assert_eq!(
        result["level_schedule"]["ready_for_progressive_floor_stages"],
        false
    );
    assert_eq!(
        result["level_schedule"]["subject_reference_integrity_verified"],
        true
    );
    let real_queries = fs::read_dir(root.join("projections"))
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.starts_with("query-") && n.ends_with(".json")
        })
        .count();
    assert_eq!(real_queries, if old_carrier_fallback { 1 } else { 2 });
    assert_eq!(digest(&source), source_sha);
    assert!(root
        .join(if old_carrier_fallback {
            "projections/query-001.png"
        } else {
            "projections/query-002.png"
        })
        .is_file());
    println!(
        "actual optional title lookup/old-carrier fallback and one native visual crop, proof {}",
        root.display()
    );
}

/// A genuine full path: title lookup → actual tighter source crop → current
/// editable native floor → independent current-floor cross-level feedback.
/// All floor dimensions below are deliberately generic nominal fixture values,
/// not inferred measurements or a reconstruction of the public building.
#[test]
#[ignore = "actual public source plus native model/renderer and localhost roles only"]
fn actual_sheet_crop_reaches_native_current_floor_cross_level_supervisor() {
    use std::{net::TcpStream, thread, time::Instant};
    use tomoai_core::{
        desktop_agent_embedded::{
            DesktopAgentMode, DesktopAgentOptions, DesktopAttachment, DesktopAttachmentKind,
            DesktopDwgReferenceOptions, DesktopEmbeddedConfig, DesktopProfessionalOptions,
            EmbeddedDesktopAgentRun,
        },
        desktop_agent_run::DesktopAgentGrant,
    };
    fn receive(listener: &TcpListener) -> (TcpStream, Value) {
        listener.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(180);
        let (mut socket, _) = loop {
            match listener.accept() {
                Ok(s) => break s,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(Instant::now() < deadline, "local role not reached");
                    thread::sleep(Duration::from_millis(20));
                }
                Err(e) => panic!("{e}"),
            }
        };
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(120)))
            .unwrap();
        let mut reader = BufReader::new(&mut socket);
        let mut n = 0;
        loop {
            let mut l = String::new();
            assert_ne!(reader.read_line(&mut l).unwrap(), 0);
            if l == "\r\n" {
                break;
            }
            if let Some((k, v)) = l.split_once(':') {
                if k.eq_ignore_ascii_case("content-length") {
                    n = v.trim().parse().unwrap();
                }
            }
        }
        let mut bytes = vec![0; n];
        reader.read_exact(&mut bytes).unwrap();
        drop(reader);
        (socket, serde_json::from_slice(&bytes).unwrap())
    }
    fn respond(mut socket: TcpStream, model: &str, v: Value) {
        let c = json!({"object":"chat.completion.chunk","id":"sheet-floor-fixture","model":model,"choices":[{"index":0,"delta":{"content":v.to_string()},"finish_reason":"stop"}]});
        let u = json!({"object":"chat.completion.chunk","id":"sheet-floor-fixture","model":model,"choices":[],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}});
        let body = format!("data: {c}\n\ndata: {u}\n\ndata: [DONE]\n\n");
        write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        )
        .unwrap();
    }
    fn frame(request: &Value) -> Value {
        serde_json::from_str(
            request["messages"][1]["content"][0]["text"]
                .as_str()
                .unwrap(),
        )
        .unwrap()
    }
    fn contains_png(request: &Value, path: &Path) -> bool {
        let uri = format!("data:image/png;base64,{}", base64(&fs::read(path).unwrap()));
        request["messages"][1]["content"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["image_url"]["url"] == uri)
    }
    let path = |k| PathBuf::from(std::env::var_os(k).expect(k));
    let native = path("TOMOAI_CAD_ARCH_NATIVE");
    let source = path("TOMOAI_PUBLIC_DWG");
    let curl = path("TOMOAI_COMPAT_CURL");
    let source_sha = digest(&source);
    let native_sha = digest(&native);
    let curl_sha = digest(&curl);
    let root = std::env::temp_dir().join(format!(
        "tomoai-sheet-native-floor-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let run_root = root.join("run");
    let professional = run_root.join("professional");
    let selected_crop =
        professional.join("schedule/cad-source/projections/query-002.transport.png");
    let current_stage = professional.join("floor-01/round-01/floor-accumulation");
    let builder = TcpListener::bind("127.0.0.1:0").unwrap();
    let builder_port = builder.local_addr().unwrap().port();
    let supervisor = TcpListener::bind("127.0.0.1:0").unwrap();
    let supervisor_port = supervisor.local_addr().unwrap().port();
    let build_crop = selected_crop.clone();
    let build_proof = professional.clone();
    let build = thread::spawn(move || {
        let mut chosen_region = Value::Null;
        for turn in 0..4 {
            let (socket, req) = receive(&builder);
            let f = frame(&req);
            let d = match turn {
                0 => {
                    assert!(f["sheet_lookup_rule"].is_string());
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"find_sheet_candidates","text_contains":"pianta","limit":32}})
                }
                1 => {
                    let o = f["observations"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|o| o["result"]["sheet_search"].is_object())
                        .unwrap();
                    let candidates = &o["result"]["sheet_search"]["candidate_evidence"];
                    assert_eq!(candidates["semantic_role_verified"], false);
                    let candidate = candidates["candidates"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|c| c["regions"].as_array().is_some_and(|a| !a.is_empty()))
                        .unwrap();
                    let original = &o["result"]["rows"]
                        [candidate["source_row_index"].as_u64().unwrap() as usize - 1];
                    assert_eq!(
                        candidate["source_handle_path_hex"],
                        original["source_handle_path_hex"]
                    );
                    chosen_region = candidate["regions"][0]["suggested_crop_region_xy"].clone();
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"visual","region_xy":chosen_region}})
                }
                2 => {
                    let o = f["observations"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|o| o["result"]["kind"] == "visual")
                        .unwrap();
                    assert_eq!(o["result"]["region_xy"], chosen_region);
                    assert!(contains_png(&req, &build_crop));
                    assert!(!build_proof.join("floor-01").exists());
                    let rf = json!({"kind":"cad_region","receipt_id":o["receipt_id"]});
                    json!({"type":"level_schedule","subject":"building","subject_references":[rf.clone()],"levels":[{"level_id":"base","elevation_mm":0,"elevation_basis":"adjustable_assumption","plan_reference":rf.clone(),"group":"floor-a"},{"level_id":"next","elevation_mm":3000,"elevation_basis":"adjustable_assumption","plan_reference":rf,"group":"floor-b"}]})
                }
                _ => {
                    assert_eq!(f["floor_stage_context"]["group"], "floor-a");
                    assert_eq!(f["floor_stage_context"]["elevation_mm"], 0);
                    assert!(f["scope"]
                        .as_str()
                        .unwrap()
                        .starts_with("Current floor only."));
                    assert!(
                        contains_png(&req, &build_crop),
                        "actual selected sheet crop must reach current builder"
                    );
                    let part = |key: &str, role: &str, origin, size| json!({"key":key,"role":role,"material":"stone","rect":{"origin_mm":origin,"size_mm":size},"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Generic editable concept dimensions for fixture, not measurements of the source."});
                    let layout = json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"sheet-floor","evidence":{"kind":"explicit_concept"},"materials":[{"key":"stone","rgb":[180,180,180]}],"prototypes":[{"key":"trial-bay","local_min_mm":[0,0,-100],"extent_mm":[2000,1200,3700],"parts":[part("slab","floor",[0,0,-100],[2000,1200,100]),part("wall","wall",[0,0,0],[2000,200,3600])],"protected_voids":[]}],"instances":[{"key":"bay","prototype":"trial-bay","group":f["floor_stage_context"]["group"],"origin_mm":[0,0,0]}]});
                    json!({"type":"call","tool":"component_layout","arguments":layout,"finish_if_prepared":true})
                }
            };
            respond(socket, "sheet-builder-fixture", d);
        }
    });
    let review_crop = selected_crop.clone();
    let review_stage = current_stage.clone();
    let review = thread::spawn(move || {
        let (socket, req) = receive(&supervisor);
        let f = frame(&req);
        assert!(
            contains_png(&req, &review_crop),
            "same actual selected sheet crop must reach supervisor"
        );
        assert!(
            contains_png(&req, &review_stage.join("preview/preview.png")),
            "genuine cumulative native screenshot must reach supervisor"
        );
        let r = &f["current_document_summary"]["floor_stage_scope"]["stage"]
            ["current_floor_cross_level_review"];
        assert_eq!(r["state"], "observed_current_group");
        assert_eq!(r["actual_rectangular_occurrences_checked"], 2);
        assert_eq!(r["above_next_level_count"], 1);
        assert_eq!(r["below_level_count"], 1);
        assert_eq!(r["structural_or_circulation_verified"], false);
        let wall = r["examples"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["declared_role"] == "wall")
            .unwrap();
        assert_eq!(wall["nominal_z_mm"], json!([0, 3600]));
        assert!(r["examples"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["declared_role"] == "floor"
                && v["review_purpose"] == "possible_floor_thickness"));
        let name = wall["member"].as_str().unwrap();
        respond(
            socket,
            "sheet-supervisor-fixture",
            json!({"decision":"revise","deviations":[format!("Current stage wall {name} extends 600 mm past the nominal next level.")],"local_corrections":[format!("Review only the declared current-stage wall {name}; revise nominal top to 3000 mm, preserve slab thickness and other geometry.")],"user_question":null}),
        );
    });
    let config = DesktopEmbeddedConfig {
        native,
        native_sha,
        curl,
        curl_sha,
        provider: CompatibleProvider::Local { port: builder_port },
        model: "sheet-builder-fixture".into(),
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
            supervisor_model: "sheet-supervisor-fixture".into(),
            supervisor_vision_documentation: None,
            rounds: 1,
            max_task_tokens: 100000,
            time_budget_seconds: 10800,
            allow_supervisor_review: true,
        }),
        source_context: None,
        attachments: vec![DesktopAttachment {
            path: source.clone(),
            sha256: source_sha.clone(),
            kind: DesktopAttachmentKind::DwgReference(DesktopDwgReferenceOptions {
                explicit_units: None,
                allow_derived_text: true,
            }),
        }],
        allow_image_vision: true,
    };
    let mut run = EmbeddedDesktopAgentRun::start(
        &config,
        &grant,
        &opts,
        &run_root,
        "Build an adjustable generic concept from the supplied public drawing.",
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(900);
    loop {
        let status = run.poll();
        if status["phase"] == "terminal" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "sheet-floor fixture timeout {status}"
        );
        thread::sleep(Duration::from_millis(100));
    }
    build.join().unwrap();
    review.join().unwrap();
    let receipt: Value =
        serde_json::from_slice(&fs::read(professional.join("complete.json")).unwrap()).unwrap();
    assert_eq!(receipt["state"], "floor_review_incomplete");
    assert_eq!(receipt["reported_tokens"], 650);
    assert_eq!(receipt["token_usage_complete"], true);
    assert_eq!(
        receipt["progressive_floor_workflow"]["accepted_floors"],
        json!([])
    );
    assert_eq!(receipt["project_write_authorized"], false);
    assert!(!professional.join("floor-02").exists());
    assert!(current_stage.join("preview/checkpoint.json").is_file());
    let stage: Value =
        serde_json::from_slice(&fs::read(current_stage.join("stage.json")).unwrap()).unwrap();
    assert_eq!(
        stage["current_floor_cross_level_review"]["cross_level_count"],
        2
    );
    assert_eq!(digest(&source), source_sha);
    println!("actual title→crop→native current floor→independent actionable review; generic concept fixture {}",root.display());
}
