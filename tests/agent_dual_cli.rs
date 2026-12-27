//! Two local protocol roles, actual CLI/MCP/native build and same-history edit.
//! No remote inference, no building-name preset, no synthetic native checkpoint.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
fn digest(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn receive(l: &TcpListener) -> TcpStream {
    let deadline = Instant::now() + Duration::from_secs(240);
    loop {
        match l.accept() {
            Ok((s, _)) => {
                s.set_nonblocking(false).unwrap();
                s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
                return s;
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(15))
            }
            Err(e) => panic!("dual localhost receiver: {e}"),
        }
    }
}
fn body(s: &TcpStream) -> Value {
    let mut r = BufReader::new(s);
    let mut length = None;
    loop {
        let mut line = String::new();
        assert_ne!(r.read_line(&mut line).unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                length = Some(v.trim().parse::<usize>().unwrap());
            }
        }
    }
    let len = length.unwrap();
    assert!(len < 8 * 1024 * 1024);
    let mut data = vec![0; len];
    r.read_exact(&mut data).unwrap();
    serde_json::from_slice(&data).unwrap()
}
fn text(v: &Value) -> Value {
    let content = &v["messages"][1]["content"];
    if let Some(s) = content.as_str() {
        return serde_json::from_str(s).unwrap();
    }
    serde_json::from_str(
        content
            .as_array()
            .unwrap()
            .iter()
            .find_map(|x| x["text"].as_str().filter(|s| s.starts_with('{')))
            .unwrap(),
    )
    .unwrap()
}
fn images(v: &Value) -> Vec<String> {
    v["messages"][1]["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x["image_url"]["url"].as_str().map(str::to_owned))
        .collect()
}
fn respond(mut s: TcpStream, value: Value, usage: bool, model: &str) {
    let chunk = json!({"object":"chat.completion.chunk","id":"dual-loopback","model":model,"choices":[{"index":0,"delta":{"content":value.to_string()},"finish_reason":"stop"}]});
    let tokens = json!({"object":"chat.completion.chunk","id":"dual-loopback","model":model,"choices":[],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}});
    let events = format!(
        "data: {chunk}\n\n{}data: [DONE]\n\n",
        if usage {
            format!("data: {tokens}\n\n")
        } else {
            String::new()
        }
    );
    write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",events.len(),events).unwrap();
}
fn recipe() -> Value {
    let part = |key: &str, origin, size| json!({"key":key,"role":"other","material":"wood","rect":{"origin_mm":origin,"size_mm":size},"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Synthetic local reference; adjustable dimensions."});
    json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"generic-frame","evidence":{"kind":"explicit_concept"},"materials":[{"key":"wood","rgb":[150,110,80]}],"prototypes":[{"key":"frame","extent_mm":[3000,500,1000],"parts":[part("panel",[0,0,0],[1000,500,1000]),part("post",[2000,0,0],[500,500,1000])],"protected_voids":[]}],"instances":[{"key":"assembly","prototype":"frame","group":"frame","origin_mm":[0,0,0]}]})
}
fn read(p: &Path) -> Value {
    serde_json::from_slice(&fs::read(p).unwrap()).unwrap()
}
fn make_ref(p: &Path) {
    let f = fs::File::create(p).unwrap();
    let mut e = png::Encoder::new(f, 16, 16);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    let data = (0..16 * 16)
        .flat_map(|i| {
            if i % 16 < 4 || i % 16 > 11 {
                [150, 110, 80]
            } else {
                [230, 230, 230]
            }
        })
        .collect::<Vec<_>>();
    e.write_header().unwrap().write_image_data(&data).unwrap();
}
const GOAL:&str="Model an editable generic concept assembly with two separate rectangular panel and post components from the supplied image; keep the post while refining the panel. This is an adjustable concept, not an as-built survey.";
const FEEDBACK: &str =
    "Narrow the panel from 1000 mm to 750 mm; retain the post and other geometry.";
fn run_fixture(unknown: bool, embedded: bool, cad: bool) {
    let root =
        PathBuf::from(std::env::var_os("TOMOAI_DUAL_PROOF_ROOT").unwrap()).join(if embedded {
            if cad {
                "embedded-professional-dwg"
            } else {
                "embedded-professional"
            }
        } else if unknown {
            "unknown-usage"
        } else {
            "revise-accept"
        });
    fs::create_dir(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let out = root.join("run");
    let reference = root.join("reference.png");
    make_ref(&reference);
    let reference_pin = digest(&fs::read(&reference).unwrap());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let port = l.local_addr().unwrap().port();
    let review_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    review_listener.set_nonblocking(true).unwrap();
    let review_port = review_listener.local_addr().unwrap().port();
    let outer = if embedded {
        out.join("professional")
    } else {
        out.clone()
    };
    let server_out = if cad {
        outer.join("component-workflow")
    } else {
        outer.clone()
    };
    let server = thread::spawn(move || {
        let scheduled_refs = if cad {
            let s = receive(&l);
            let b = body(&s);
            let f = text(&b);
            assert_eq!(f["original"], GOAL);
            assert!(f["offers"]
                .as_array()
                .unwrap()
                .iter()
                .all(|v| v["tool"] == "cad_region"));
            assert!(f["reply_contract"]["exactly_one_json_object"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["type"] == "level_schedule"));
            let refs = images(&b);
            assert!(!refs.is_empty());
            respond(
                s,
                json!({"type":"level_schedule","subject":"non_building_component","subject_references":[{"kind":"initial_image","image_index":1}],"levels":[]}),
                true,
                "fixture",
            );
            Some(refs)
        } else {
            None
        };
        let s = receive(&l);
        let b = body(&s);
        assert!(b["max_tokens"].as_u64().is_some_and(|n| n > 0 && n <= 1000));
        let f = text(&b);
        assert_eq!(f["original"], GOAL);
        assert!(f["offers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["tool"] == "component_layout"));
        let refs = images(&b);
        if cad {
            assert!(!refs.is_empty() && refs.len() <= 5);
            assert_eq!(f["cad_drawing"]["source_units"], "Unitless");
            assert_eq!(
                f["cad_drawing"]["images"].as_array().unwrap().len(),
                refs.len()
            );
            assert_eq!(scheduled_refs.as_ref().unwrap(), &refs);
            let schedule = read(&outer.join("schedule.json"));
            assert_eq!(schedule["actual_geometry_generated"], false);
            assert_eq!(
                schedule["level_schedule"]["subject"],
                "non_building_component"
            );
            assert_eq!(
                schedule["level_schedule"]["subject_reference_integrity_verified"],
                true
            );
            assert_eq!(
                schedule["level_schedule"]["non_building_fallback_eligible"],
                true
            );
        } else {
            assert_eq!(refs.len(), 1);
        }
        let s = if cad {
            respond(
                s,
                json!({"type":"call","tool":"cad_region","arguments":{"kind":"annotations","region_xy":f["cad_drawing"]["presentation_bounds_xy"],"limit":8},"finish_if_prepared":false}),
                true,
                "fixture",
            );
            let next = receive(&l);
            let wire = body(&next);
            let frame = text(&wire);
            assert!(frame["observations"]
                .as_array()
                .unwrap()
                .iter()
                .any(|o| o["status"] == "cad_region_observed"
                    && o["result"]["kind"] == "annotations"));
            assert_eq!(images(&wire), refs);
            next
        } else {
            s
        };
        let mut decision = json!({"type":"call","tool":"component_layout","arguments":recipe(),"finish_if_prepared":true});
        if cad {
            decision["architectural_intent"] = json!({"claims":[{"category":"view_role","basis":"source_referenced","note":"Fixture interpretation of the selected source plan region; not a certified orientation.","references":[{"kind":"initial_image","image_index":1}],"targets":[{"prototype":"frame","part":"panel"}],"detail":{"view_role":"plan","orientation":"unknown"}}]});
        }
        respond(s, decision, true, "fixture");
        let s = receive(&review_listener);
        let b = body(&s);
        assert!(b["max_tokens"].as_u64().is_some_and(|n| n > 0 && n <= 1000));
        assert_eq!(b["model"], "supervisor-fixture");
        let f = text(&b);
        assert_eq!(f["original_task"], GOAL);
        assert!(b.get("tools").is_none());
        assert!(f.get("offers").is_none());
        let si = images(&b);
        assert_eq!(si.len(), refs.len() + 1);
        assert_eq!(&si[..refs.len()], refs.as_slice());
        if cad {
            assert!(f.to_string().contains("source_bounds_xy"));
            assert!(f.to_string().contains("source_spatial_zoom") || refs.len() == 1);
            let ctx = &f["comparison_context"];
            assert_eq!(ctx["source_observations"][0]["id"], "image-1");
            assert_eq!(ctx["source_observations"][0]["source_region_bound"], true);
            assert!(ctx["source_observations"][0]["region_xy"].is_array());
            assert_eq!(ctx["native_views"], json!(["iso", "front", "right", "top"]));
            assert_eq!(ctx["native_zones"][1]["id"], "zone-1");
            assert_eq!(ctx["native_zones"][1]["prototype"], "frame");
            assert_eq!(ctx["metric_scale_verified"], false);
        }
        let source = server_out.join("round-01/native/document/master.checkpoint.json");
        let original = fs::read(&source).unwrap();
        let orig = read(&source);
        let preview = read(&server_out.join("round-01/preview/complete.json"));
        assert_eq!(preview["checkpoint_sha256"], digest(&original));
        assert_eq!(f["current_revision"], orig["revision"]);
        let mut advice = json!({"decision":"revise","deviations":["Panel is wider than the desired concept."],"local_corrections":[FEEDBACK],"user_question":null});
        if cad {
            advice["evidence_comparisons"] = json!([{"source_observation_id":"image-1","source_view":"plan","native_view":"top","native_zone_id":"zone-1","feature":"plan_layout","basis":"inferred","finding":"mismatch","detail":"Fixture-selected concept panel appears too wide relative to the supplied source region; nominal scale not verified.","source_claim_index":1}]);
            advice["local_corrections"]=json!([format!("{FEEDBACK} Compare image-1 and native zone-1 top panel; this is an adjustable concept.")]);
        }
        respond(s, advice, !unknown, "supervisor-fixture");
        if unknown {
            // The process must terminate without a third carrier request.
            l.set_nonblocking(true).unwrap();
            let until = Instant::now() + Duration::from_secs(2);
            while Instant::now() < until {
                assert!(
                    matches!(review_listener.accept(),Err(e) if e.kind()==std::io::ErrorKind::WouldBlock)
                );
                match l.accept() {
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(20))
                    }
                    _ => panic!("unknown usage triggered another request"),
                }
            }
            return;
        }
        let s = receive(&l);
        let b = body(&s);
        assert!(b["max_tokens"].as_u64().is_some_and(|n| n > 0 && n <= 1000));
        let f = text(&b);
        assert!(f.to_string().contains(FEEDBACK));
        assert!(f.to_string().contains(GOAL));
        if cad {
            assert!(f.to_string().contains("image-1 and native zone-1"));
            let review = read(&server_out.join("round-01/supervisor.json"));
            let evidence = &review["reference_evidence_review"];
            assert_eq!(evidence["actionable_mismatch_reported"], true);
            let comparison = &evidence["comparisons"][0];
            assert_eq!(comparison["source_observation"]["id"], "image-1");
            assert_eq!(comparison["native_zone"]["prototype"], "frame");
            assert_eq!(comparison["source_and_native_view_ids_bound"], true);
            assert_eq!(comparison["effective_finding"], "mismatch");
            assert_eq!(
                comparison["builder_claim_reference_matches_review_image"],
                true
            );
            assert_eq!(comparison["builder_claim_is_not_independent_proof"], true);
            assert_eq!(evidence["engineering_verified"], false);
            assert_eq!(evidence["metric_scale_verified"], false);
        }
        assert_eq!(images(&b), si);
        let groups = f["grouped_members"].as_array().unwrap();
        let panel = groups
            .iter()
            .find(|g| g["prototype"] == "frame" && g["part"] == "panel")
            .unwrap();
        assert_eq!(panel["members"].as_array().unwrap().len(), 1);
        respond(
            s,
            json!({"type":"revise_grouped_members","targets":[{"prototype":"frame","part":"panel","repeat_indices":[0],"replacements":[{"key":"narrow","origin_mm":[0,0,0],"size_mm":[750,500,1000]}]}]}),
            true,
            "fixture",
        );
        let s = receive(&review_listener);
        let b = body(&s);
        assert!(b["max_tokens"].as_u64().is_some_and(|n| n > 0 && n <= 1000));
        assert_eq!(b["model"], "supervisor-fixture");
        let f = text(&b);
        let si2 = images(&b);
        assert_eq!(f["original_task"], GOAL);
        assert!(b.get("tools").is_none());
        assert_eq!(si2.len(), refs.len() + 1);
        assert_eq!(&si2[..refs.len()], refs.as_slice());
        assert_ne!(si2.last(), si.last());
        assert_eq!(fs::read(&source).unwrap(), original);
        let next = read(&server_out.join("round-02/native/successor.checkpoint.json"));
        let previous = orig["edits"].as_array().unwrap();
        let newer = next["edits"].as_array().unwrap();
        assert_eq!(previous.len() + 1, newer.len());
        assert_eq!(&newer[..previous.len()], previous);
        assert_eq!(
            next["revision"].as_u64().unwrap(),
            orig["revision"].as_u64().unwrap() + 1
        );
        assert_eq!(f["current_revision"], next["revision"]);
        let original_doc = &previous.last().unwrap()["document"];
        let updated_doc = &newer.last().unwrap()["document"];
        let before_objects = original_doc["objects"].as_array().unwrap();
        let after_objects = updated_doc["objects"].as_array().unwrap();
        assert_eq!(before_objects.len(), 2);
        assert_eq!(after_objects.len(), 2);
        let preserved = before_objects
            .iter()
            .filter(|x| after_objects.contains(x))
            .count();
        assert_eq!(preserved, 1);
        let removed = before_objects
            .iter()
            .find(|x| !after_objects.iter().any(|y| y["id"] == x["id"]))
            .unwrap();
        let added = after_objects
            .iter()
            .find(|x| !before_objects.iter().any(|y| y["id"] == x["id"]))
            .unwrap();
        assert!(removed["name"].as_str().unwrap().contains("panel"));
        assert_ne!(removed["id"], added["id"]);
        for field in ["instances", "groups", "materials", "layers"] {
            assert_eq!(original_doc[field], updated_doc[field]);
        }
        assert_eq!(
            read(&server_out.join("round-02/native/result.json"))["single_undo"],
            true
        );
        let mut advice = json!({"decision":"accept","deviations":[],"local_corrections":[],"user_question":null});
        if cad {
            advice["evidence_comparisons"] = json!([{"source_observation_id":"image-1","source_view":"plan","native_view":"top","native_zone_id":"zone-1","feature":"plan_layout","basis":"inferred","finding":"consistent_visible","detail":"Fixture selected concept correction is reflected in the new top projection; not measured."},
            {"source_observation_id":"image-1","source_view":"section","native_view":"front","native_zone_id":"whole_model","feature":"story_count","basis":"inferred","finding":"consistent_visible","detail":"No actual native section panel; this comparison must remain unknown."}]);
        }
        respond(s, advice, true, "supervisor-fixture");
    });
    if embedded {
        use tomoai_core::{
            agent_provider::compatible::CompatibleProvider, desktop_agent_embedded::*,
            desktop_agent_run::DesktopAgentGrant,
        };
        let config = DesktopEmbeddedConfig {
            native: PathBuf::from(std::env::var_os("TOMOAI_BUILDING_NATIVE_CLI").unwrap()),
            native_sha: std::env::var("TOMOAI_BUILDING_NATIVE_SHA256").unwrap(),
            curl: PathBuf::from(std::env::var_os("TOMOAI_COMPAT_CURL").unwrap()),
            curl_sha: std::env::var("TOMOAI_COMPAT_CURL_SHA").unwrap(),
            provider: CompatibleProvider::Local { port },
            model: "fixture".into(),
            pdf: None,
            timeout_seconds: if cad { 10800 } else { 120 },
            max_task_tokens: None,
            max_output_tokens: Some(1000),
        };
        let grant = DesktopAgentGrant {
            public_text: true,
            public_research: false,
            researched_concept: false,
            isolated_draft: true,
            preview: true,
        };
        let source = DesktopSourceContext {
            document_id: "native-host-test".into(),
            revision: 8,
            selection_ids: vec![],
        };
        let options = DesktopAgentOptions {
            mode: DesktopAgentMode::Professional(DesktopProfessionalOptions {
                supervisor_provider: CompatibleProvider::Local { port: review_port },
                supervisor_model: "supervisor-fixture".into(),
                supervisor_vision_documentation: None,
                rounds: if cad { 16 } else { 2 },
                max_task_tokens: 80000,
                time_budget_seconds: if cad { 10800 } else { 600 },
                allow_supervisor_review: true,
            }),
            source_context: Some(source.clone()),
            attachments: if cad {
                let drawing =
                    PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_SYNTHETIC_DWG").unwrap());
                vec![DesktopAttachment {
                    sha256: digest(&fs::read(&drawing).unwrap()),
                    path: drawing,
                    kind: DesktopAttachmentKind::DwgReference(DesktopDwgReferenceOptions {
                        explicit_units: Some("mm".into()),
                        allow_derived_text: true,
                    }),
                }]
            } else {
                vec![DesktopAttachment {
                    path: reference,
                    sha256: reference_pin,
                    kind: DesktopAttachmentKind::Image,
                }]
            },
            allow_image_vision: true,
        };
        let mut run =
            EmbeddedDesktopAgentRun::start(&config, &grant, &options, &out, GOAL).unwrap();
        assert!(run.source_matches(&source));
        let mut changed = source.clone();
        changed.revision += 1;
        assert!(!run.source_matches(&changed));
        let deadline = Instant::now() + Duration::from_secs(600);
        let status = loop {
            let v = run.poll();
            if v["state"] != "running" {
                break v;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(25));
        };
        fs::write(
            root.join("status.json"),
            serde_json::to_vec(&status).unwrap(),
        )
        .unwrap();
        assert_eq!(
            status["state"], "isolated_native_draft_verified",
            "{status}"
        );
        assert_eq!(status["orchestration"], "embedded_tomoai_core");
        assert_eq!(status["cli_reported_state"], "supervisor_accepted");
        assert_eq!(status["supervisor_accepted"], true);
        assert_eq!(status["reported_tokens"], if cad { 780 } else { 520 });
        assert_eq!(status["provider_mode"], "loopback_response");
        assert_eq!(
            status["provider_boundary_attempts"],
            if cad { 6 } else { 4 }
        );
        assert_eq!(status["actual_remote_model_calls"], 0);
        assert_eq!(
            status["role_stages"].as_array().unwrap().len(),
            if cad { 5 } else { 4 }
        );
        assert_eq!(
            status["checkpoint_sha256"],
            digest(&fs::read(out.join(status["checkpoint_leaf"].as_str().unwrap())).unwrap())
        );
        assert_eq!(
            status["preview_sha256"],
            digest(&fs::read(out.join(status["preview_leaf"].as_str().unwrap())).unwrap())
        );
        assert_eq!(status["project_write_authorized"], false);
        assert_eq!(status["native_revision"], 9);
        if cad {
            let source = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_SYNTHETIC_DWG").unwrap());
            assert_eq!(
                digest(&fs::read(source).unwrap()),
                status["source_sha256"].as_str().unwrap()
            );
            assert_eq!(status["geometry_kind"], "dwg_architectural_concept");
            assert_eq!(status["scale_verified"], false);
            assert_eq!(status["append_eligible"], true);
            assert_eq!(
                status["progressive_floor_workflow"]["subject"],
                "non_building_component"
            );
            assert_eq!(status["progressive_floor_workflow"]["completed"], false);
            let evidence = &status["last_supervisor_review"]["reference_evidence_review"];
            assert_eq!(
                evidence["comparisons"][0]["effective_finding"],
                "consistent_visible"
            );
            assert_eq!(evidence["comparisons"][1]["effective_finding"], "unknown");
            assert_eq!(evidence["visual_fidelity_verified"], false);
            assert_eq!(evidence["survey_verified"], false);
            assert_eq!(evidence["engineering_verified"], false);
        }
        assert_eq!(run.poll(), status);
        server.join().unwrap();
        return;
    }
    let mut c = Command::new(env!("CARGO_BIN_EXE_tomoai"));
    c.args([
        "agent-compatible-dual-build",
        "--provider",
        "local",
        "--model",
        "fixture",
        "--local-port",
        &port.to_string(),
        "--supervisor-provider",
        "local",
        "--supervisor-model",
        "supervisor-fixture",
        "--supervisor-local-port",
        &review_port.to_string(),
        "--timeout-seconds",
        "120",
        "--max-rounds",
        "2",
        "--max-output-tokens",
        "1000",
        "--max-task-tokens",
        "80000",
        "--time-budget-seconds",
        "600",
        "--allow-public-text",
        "--allow-isolated-draft",
        "--allow-public-component-controls",
        "--allow-grouped-member-revision",
        "--allow-supervisor-review",
        "--allow-local-reference-image-vision",
    ])
    .arg("--curl")
    .arg(std::env::var_os("TOMOAI_COMPAT_CURL").unwrap())
    .arg("--curl-sha256")
    .arg(std::env::var_os("TOMOAI_COMPAT_CURL_SHA").unwrap())
    .arg("--native-cli")
    .arg(std::env::var_os("TOMOAI_BUILDING_NATIVE_CLI").unwrap())
    .arg("--native-sha256")
    .arg(std::env::var_os("TOMOAI_BUILDING_NATIVE_SHA256").unwrap())
    .arg("--out")
    .arg(&out)
    .arg("--local-reference-image")
    .arg(&reference)
    .arg(reference_pin)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    for key in [
        "OPENAI_API_KEY",
        "DEEPSEEK_API_KEY",
        "OPENROUTER_API_KEY",
        "GEMINI_API_KEY",
        "OPENCODE_API_KEY",
    ] {
        c.env_remove(key);
    }
    let mut child = c.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(GOAL.as_bytes())
        .unwrap();
    let result = child.wait_with_output().unwrap();
    let value: Value = serde_json::from_slice(&result.stdout)
        .unwrap_or_else(|e| panic!("{e}; stderr {}", String::from_utf8_lossy(&result.stderr)));
    fs::write(root.join("result.json"), &result.stdout).unwrap();
    assert!(
        result.status.success(),
        "{value}; stderr {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        value["state"],
        if unknown {
            "usage_unknown"
        } else {
            "supervisor_accepted"
        },
        "{value}"
    );
    assert_eq!(value["actual_geometry_generated"], true);
    assert_eq!(value["reported_tokens"], if unknown { 130 } else { 520 });
    assert_eq!(
        value["stage_receipts"].as_array().unwrap().len(),
        if unknown { 1 } else { 2 }
    );
    server.join().unwrap();
}
#[test]
#[ignore = "explicit pinned local curl/native and fresh proof directory; no remote provider"]
fn actual_dual_preview_to_same_history_revision_and_accept() {
    run_fixture(false, false, false);
}
#[test]
#[ignore = "explicit pinned local curl/native and fresh proof directory; no remote provider"]
fn actual_dual_unknown_supervisor_usage_retains_model_without_replay() {
    run_fixture(true, false, false);
}

// A real valid analytic native draft cannot be continued by the flat grouped
// editor. Keep its actual checkpoint and PNG, without purchasing a review.
#[test]
#[ignore = "explicit pinned local curl/native and fresh proof directory; no remote provider"]
fn actual_dual_unsupported_analytic_initial_retained_without_review() {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    let root = PathBuf::from(std::env::var_os("TOMOAI_DUAL_PROOF_ROOT").unwrap())
        .join("unsupported-analytic");
    fs::create_dir(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let out = root.join("run");
    let reference = root.join("reference.png");
    make_ref(&reference);
    let reference_pin = digest(&fs::read(&reference).unwrap());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let port = l.local_addr().unwrap().port();
    let done = Arc::new(AtomicBool::new(false));
    let worker_done = done.clone();
    let server = thread::spawn(move || {
        let s = receive(&l);
        let b = body(&s);
        let f = text(&b);
        assert!(f["offers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|o| o["tool"] == "analytic_component_layout"));
        let plan = json!({"schema":"tomoai.component-layout/2","units":"mm","destination":"new_isolated_checkpoint","building_key":"round-plinth","evidence":{"kind":"explicit_concept"},
          "materials":[{"key":"stone","rgb":[100,110,120]}],"prototypes":[{"key":"plinth","local_min_mm":[-500,-500,0],"extent_mm":[1000,1000,500],"parts":[{"key":"round","role":"other","material":"stone","basis":"explicit_concept_assumption","photo_region_note":"Adjustable generic circular plinth.","shape":{"kind":"disk_prism","center_mm":[0,0],"base_mm":0,"height_mm":500,"radius_mm":250},"repeats":[]}],"protected_voids":[]}],"instances":[{"key":"one","prototype":"plinth","group":"base","origin_mm":[0,0,0]}]});
        let preflight = tomoai_core::component_layout_analytic::prepare_analytic_component_layout(
            &serde_json::to_vec(&plan).unwrap(),
        );
        assert!(preflight.is_ok(), "{:?}", preflight.err());
        respond(
            s,
            json!({"type":"call","tool":"analytic_component_layout","arguments":plan,"finish_if_prepared":true}),
            true,
            "fixture",
        );
        let deadline = Instant::now() + Duration::from_secs(240);
        while !worker_done.load(Ordering::Acquire) && Instant::now() < deadline {
            match l.accept() {
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(20))
                }
                _ => panic!(
                    "unsupported valid analytic initial draft crossed another provider boundary"
                ),
            }
        }
    });
    let mut c = Command::new(env!("CARGO_BIN_EXE_tomoai"));
    c.args([
        "agent-compatible-dual-build",
        "--provider",
        "local",
        "--model",
        "fixture",
        "--local-port",
        &port.to_string(),
        "--timeout-seconds",
        "120",
        "--max-rounds",
        "2",
        "--max-task-tokens",
        "80000",
        "--time-budget-seconds",
        "600",
        "--allow-public-text",
        "--allow-isolated-draft",
        "--allow-public-component-controls",
        "--allow-grouped-member-revision",
        "--allow-supervisor-review",
        "--allow-local-reference-image-vision",
    ])
    .arg("--curl")
    .arg(std::env::var_os("TOMOAI_COMPAT_CURL").unwrap())
    .arg("--curl-sha256")
    .arg(std::env::var_os("TOMOAI_COMPAT_CURL_SHA").unwrap())
    .arg("--native-cli")
    .arg(std::env::var_os("TOMOAI_BUILDING_NATIVE_CLI").unwrap())
    .arg("--native-sha256")
    .arg(std::env::var_os("TOMOAI_BUILDING_NATIVE_SHA256").unwrap())
    .arg("--out")
    .arg(&out)
    .arg("--local-reference-image")
    .arg(&reference)
    .arg(reference_pin)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    for key in [
        "OPENAI_API_KEY",
        "DEEPSEEK_API_KEY",
        "OPENROUTER_API_KEY",
        "GEMINI_API_KEY",
        "OPENCODE_API_KEY",
    ] {
        c.env_remove(key);
    }
    let mut child = c.spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"Create an editable native conceptual circular disk plinth, with radius and height treated as adjustable concept assumptions. Do not search.").unwrap();
    let r = child.wait_with_output().unwrap();
    done.store(true, Ordering::Release);
    let v: Value = serde_json::from_slice(&r.stdout).unwrap();
    fs::write(root.join("result.json"), &r.stdout).unwrap();
    assert!(r.status.success(), "{v}");
    assert_eq!(v["state"], "local_revision_unsupported", "{v}");
    assert_eq!(v["actual_geometry_generated"], true);
    assert_eq!(v["reported_tokens"], 130);
    assert_eq!(v["stage_receipts"][0]["local_revision_supported"], false);
    assert!(v["stage_receipts"][0].get("supervisor_receipt").is_none());
    assert!(out
        .join("round-01/native/document/master.checkpoint.json")
        .is_file());
    assert!(out.join("round-01/preview/preview.png").is_file());
    assert!(!out.join("round-02").exists());
    server.join().unwrap();
}

#[test]
#[ignore = "actual in-process professional worker; two independent local provider fixtures and native B-Rep"]
fn actual_embedded_professional_same_history() {
    run_fixture(false, true, false);
}

#[test]
#[ignore = "actual local native DWG source projections and independent two-role revision"]
fn actual_embedded_professional_dwg_same_history() {
    run_fixture(false, true, true);
}
