//! Actual host-bound source reference set catalogue and exact native crop via local provider protocol.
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
#[ignore = "actual public reference set ID and pending image; no paid provider"]
fn actual_reference_set_catalog_and_id_crop() {
    run_fixture(false);
}
#[test]
#[ignore = "actual native source prep then same TOMOAI Agent reference set MCP, no paid provider"]
fn actual_attachment_source_to_reference_set_and_id_crop() {
    run_fixture(true);
}
fn run_fixture(automatic: bool) {
    let path = |k| PathBuf::from(std::env::var_os(k).expect(k));
    let native = path("TOMOAI_CAD_ARCH_NATIVE");
    let source = path("TOMOAI_PUBLIC_DWG");
    let curl = path("TOMOAI_COMPAT_CURL");
    let source_sha = digest(&source);
    let native_sha = digest(&native);
    let root = std::env::temp_dir().join(format!(
        "tomoai-reference-set-reader-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let reference_root = if automatic {
        root.join("reference-set")
    } else {
        path("TOMOAI_REFERENCE_SET_ROOT")
    };
    let manifest_path = reference_root.join("reference-set.json");
    if automatic {
        assert!(!reference_root.exists());
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let fixture_finished = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let fixture_finished_server = fixture_finished.clone();
    let cfg = CompatibleConfig::new(
        CompatibleProvider::Local { port },
        "cad-reference-set-fixture",
        None,
        120,
    )
    .unwrap()
    .with_non_streaming()
    .with_max_task_tokens(100_000)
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
    if automatic {
        host.enable_prepare_dwg_reference_set(300).unwrap();
    } else {
        host.enable_local_dwg_reference_set(
            &reference_root,
            &digest(&manifest_path),
            &source_sha,
            &native_sha,
        )
        .unwrap();
    }
    let shared = root.clone();
    let original_root = reference_root.clone();
    let server = std::thread::spawn(move || {
        let mut chosen = Value::Null;
        let mut manifest = Value::Null;
        let mut manifest_pin = String::new();
        let mut second_region = Value::Null;
        let mut visual_receipt = Value::Null;
        let mut first_curve_receipt = Value::Null;
        let mut second_curve_receipt = Value::Null;
        let mut catalog_receipt = Value::Null;
        let mut chosen_row_index = 0usize;
        let mut frame_sizes = Vec::new();
        for turn in 0..8 {
            let (mut stream, _) = loop {
                match listener.accept() {
                    Ok(pair) => break pair,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(
                            !fixture_finished_server.load(std::sync::atomic::Ordering::Acquire),
                            "actual host terminated before expected localhost fixture request"
                        );
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    Err(e) => panic!("actual localhost fixture listener: {e}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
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
            frame_sizes.push(text.len());
            assert!(
                text.len() < 98_000,
                "actual source text frame bytes {}",
                text.len()
            );
            let frame: Value = serde_json::from_str(text).unwrap();
            let expansion = frame["cad_source_virtual_expansion"]
                .as_str()
                .expect("actual model-facing virtual INSERT guidance");
            assert!(
                expansion.contains("nested INSERTs")
                    && expansion.contains("original blocks are unchanged")
                    && expansion.contains("remain unknown")
            );
            let observations = frame["observations"].as_array().unwrap();
            let decision = match turn {
                0 => {
                    // The automatic path must have created the source set from
                    // the actual selected input *before* any provider request.
                    manifest = serde_json::from_slice(
                        &fs::read(original_root.join("reference-set.json")).unwrap(),
                    )
                    .unwrap();
                    manifest_pin = digest(&original_root.join("reference-set.json"));
                    assert_eq!(manifest["provider_calls"], 0);
                    assert_eq!(manifest["geometry_written"], false);
                    assert_eq!(
                        frame["cad_drawing"]["reference_set"]["manifest_sha256"],
                        manifest_pin
                    );
                    if automatic {
                        assert_eq!(
                            frame["cad_drawing"]["reference_set_preparation"]["state"],
                            "actual_local_reference_set_prepared"
                        );
                    }
                    if automatic {
                        assert!(manifest["overview"]["native_receipt_sha256"].is_string());
                        assert_eq!(
                            frame["cad_drawing"]["images"][0]["reference_set"]
                                ["native_receipt_pin_declared"],
                            true
                        );
                    }

                    assert_eq!(frame["cad_drawing"]["images"].as_array().unwrap().len(), 1);
                    assert_eq!(
                        frame["cad_drawing"]["images"][0]["reference_set"]["native_requery"],
                        false
                    );
                    assert_eq!(
                        fs::read(shared.join("projections/overview.png")).unwrap(),
                        fs::read(
                            original_root
                                .join(manifest["overview"]["image_path"].as_str().unwrap())
                        )
                        .unwrap()
                    );
                    assert!(frame["reference_set_workflow"].is_string());
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"reference_set_catalog","offset":0,"limit":32}})
                }
                1 => {
                    let o = observations
                        .iter()
                        .find(|o| o["result"]["schema"] == "tomoai.dwg-reference-set-catalog/1")
                        .expect("actual host-bound catalogue");
                    let r = &o["result"];
                    assert_eq!(r["manifest_sha256"], manifest_pin);
                    assert_eq!(r["registration_state"], "unknown");
                    assert_eq!(r["measurement_verified"], false);
                    assert!(r["catalog_order"].is_string());
                    assert_eq!(r["catalog_projection"], "compact_navigation_page");
                    assert!(r["original_observation_sha256"].is_string());
                    catalog_receipt = o["receipt_id"].clone();
                    let candidates = r["sheets"].as_array().unwrap();
                    assert!(!candidates.is_empty());
                    assert!(candidates.iter().all(|c| c.get("image_path").is_none()
                        && c.get("native_receipt_path").is_none()
                        && c["semantic_role_verified"] == false));
                    let candidate = candidates
                        .iter()
                        .find(|c| c["title_association_state"] == "single_title_candidate")
                        .or_else(|| {
                            candidates
                                .iter()
                                .find(|c| c["title_occurrence_count"].as_u64().unwrap_or(0) > 0)
                        })
                        .unwrap_or(&candidates[0]);
                    chosen_row_index = candidates
                        .iter()
                        .position(|c| c["sheet_id"] == candidate["sheet_id"])
                        .unwrap()
                        + 1;
                    second_region = candidates
                        .iter()
                        .find(|c| {
                            c["region_xy"] != candidate["region_xy"]
                                && c["title_association_state"] == "single_title_candidate"
                        })
                        .or_else(|| {
                            candidates
                                .iter()
                                .find(|c| c["region_xy"] != candidate["region_xy"])
                        })
                        .expect("actual distinct candidate source region")["region_xy"]
                        .clone();
                    chosen = manifest["sheets"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|s| s["sheet_id"] == candidate["sheet_id"])
                        .unwrap()
                        .clone();
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"reference_set_sheet","sheet_id":candidate["sheet_id"]}})
                }
                2 => {
                    let o = observations
                        .iter()
                        .find(|o| o["result"]["reference_set"].is_object())
                        .expect("actual reused native crop receipt");
                    let r = &o["result"];
                    assert_eq!(r["kind"], "visual");
                    assert_eq!(r["reference_set"]["sheet_id"], chosen["sheet_id"]);
                    assert_eq!(r["reference_set"]["native_requery"], false);
                    assert_eq!(r["region_xy"], chosen["region_xy"]);
                    assert_eq!(r["image"]["native_png_sha256"], chosen["sha256"]);
                    let original_png = original_root.join(chosen["image_path"].as_str().unwrap());
                    let original_receipt =
                        original_root.join(chosen["native_receipt_path"].as_str().unwrap());
                    let copied_png = shared.join("projections/query-001.png");
                    let copied_receipt = shared.join("projections/query-001.json");
                    assert_eq!(
                        fs::read(&copied_png).unwrap(),
                        fs::read(&original_png).unwrap()
                    );
                    assert_eq!(
                        fs::read(&copied_receipt).unwrap(),
                        fs::read(&original_receipt).unwrap()
                    );
                    assert_eq!(
                        r["reference_set"]["native_receipt_pin_declared"],
                        chosen["native_receipt_sha256"].is_string()
                    );
                    if let Some(pin) = chosen["native_receipt_sha256"].as_str() {
                        assert_eq!(digest(&copied_receipt), pin);
                        assert_eq!(r["reference_set"]["manifest_native_receipt_sha256"], pin);
                    }
                    let transport = shared.join("projections/query-001.transport.png");
                    let transport = if transport.is_file() {
                        transport
                    } else {
                        copied_png.clone()
                    };
                    let expected = format!(
                        "data:image/png;base64,{}",
                        base64(&fs::read(&transport).unwrap())
                    );
                    assert_eq!(
                        request["messages"][1]["content"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .filter(|p| p["type"] == "image_url")
                            .count(),
                        1,
                        "source-only selected crop replaces repetitive overview"
                    );
                    assert!(request["messages"][1]["content"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|i| i["image_url"]["url"].as_str() == Some(expected.as_str())));
                    fs::write(shared.join("reference-set-id-crop-proof.json"),serde_json::to_vec(&json!({"sheet_id":chosen["sheet_id"],"manifest_sha256":manifest_pin,"native_png_sha256":digest(&copied_png),"native_receipt_sha256":digest(&copied_receipt),"actual_transmitted_png_sha256":digest(&transport),"original_bytes_exact":true,"native_requery":false,"provider_fixture_only":true})).unwrap()).unwrap();
                    visual_receipt = o["receipt_id"].clone();
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"source_curves","region_xy":chosen["region_xy"],"limit":32}})
                }
                3 => {
                    let o = observations
                        .iter()
                        .find(|o| o["result"]["evidence_kind"] == "curves")
                        .expect("actual ROI source curves after retained crop");
                    assert_eq!(o["result"]["region_xy"], chosen["region_xy"]);
                    assert_eq!(o["result"]["source_sha256"], manifest["source_sha256"]);
                    first_curve_receipt = o["receipt_id"].clone();
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"source_curves","region_xy":second_region,"limit":32}})
                }
                4 => {
                    let o = observations
                        .iter()
                        .find(|o| {
                            o["receipt_id"] != first_curve_receipt
                                && o["result"]["evidence_kind"] == "curves"
                        })
                        .expect("actual second distinct source ROI");
                    assert_eq!(o["result"]["region_xy"], second_region);
                    assert_eq!(o["result"]["source_sha256"], manifest["source_sha256"]);
                    second_curve_receipt = o["receipt_id"].clone();
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"compare_axis_candidates","first_receipt_id":first_curve_receipt,"second_receipt_id":second_curve_receipt}})
                }
                5 => {
                    let o = observations
                        .iter()
                        .find(|o| {
                            o["result"]["schema"] == "tomoai.cad-axis-registration-candidates/1"
                        })
                        .expect("actual optional source-axis comparison");
                    let r = &o["result"];
                    assert_eq!(
                        r["source_receipt_ids"],
                        json!([first_curve_receipt, second_curve_receipt])
                    );
                    assert_eq!(r["measurement_verified"], false);
                    assert_eq!(r["automatic_selection"], false);
                    let grid = &r["axis_grid_fingerprint"];
                    assert_eq!(grid["schema"], "tomoai.axis-grid-fingerprint-candidates/1");
                    assert_eq!(grid["physical_registration_verified"], false);
                    assert_eq!(grid["automatic_selection"], false);
                    assert_eq!(grid["advisory_only"], true);
                    fs::write(shared.join("reference-set-roi-axis-proof.json"),serde_json::to_vec(&json!({"source_sha256":manifest["source_sha256"],"selected_sheet_id":chosen["sheet_id"],"visual_receipt_id":visual_receipt,"source_curve_receipt_ids":r["source_receipt_ids"],"actual_axis_candidate_state":r["state"],"axis_grid_fingerprint":r["axis_grid_fingerprint"],"measurement_verified":false,"automatic_selection":false,"unknown_allowed":true})).unwrap()).unwrap();
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"recall_observation","receipt_id":catalog_receipt,"row_indexes":[chosen_row_index]}})
                }
                6 => {
                    let o = observations
                        .iter()
                        .find(|o| o["result"]["schema"] == "tomoai.cad-recalled-observation/1")
                        .expect("actual old catalog row recall");
                    let r = &o["result"];
                    assert_eq!(r["state"], "available");
                    assert_eq!(r["original_receipt_id"], catalog_receipt);
                    assert_eq!(r["selected_rows"][0]["row_index"], chosen_row_index);
                    assert_eq!(r["selected_rows"][0]["row"]["sheet_id"], chosen["sheet_id"]);
                    assert_eq!(
                        r["selected_rows"][0]["row"]["region_xy"],
                        chosen["region_xy"]
                    );
                    assert_eq!(
                        r["selected_rows"][0]["row"]["native_png_sha256"],
                        chosen["sha256"]
                    );
                    assert_eq!(
                        r["selected_rows"][0]["row"]["manifest_native_receipt_sha256"],
                        chosen["native_receipt_sha256"]
                    );
                    assert_eq!(r["missing_row_indexes"], json!([]));
                    let catalog = observations
                        .iter()
                        .find(|o| o["receipt_id"] == catalog_receipt)
                        .expect("retained compact catalog");
                    assert_eq!(
                        r["original_observation_sha256"],
                        catalog["result"]["original_observation_sha256"]
                    );
                    fs::write(shared.join("reference-set-frame-profile.json"),serde_json::to_vec(&json!({"actual_text_frame_bytes":frame_sizes,"budget_fixture":100000,"exact_old_catalog_row_recalled":true,"original_catalog_sha256":r["original_observation_sha256"],"selected_sheet_id":chosen["sheet_id"],"actual_source_sha256":manifest["source_sha256"],"billed_tokens_estimated":false})).unwrap()).unwrap();
                    // The original overview remains truly recallable even after
                    // its redundant attachment was replaced by a regional crop.
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"reference_set_sheet","sheet_id":frame["cad_drawing"]["reference_set"]["overview_sheet_id"]}})
                }
                _ => {
                    let content = request["messages"][1]["content"].as_array().unwrap();
                    let attachments = content
                        .iter()
                        .filter_map(|p| p["image_url"]["url"].as_str())
                        .collect::<Vec<_>>();
                    assert_eq!(attachments.len(), 1);
                    let original = shared.join("projections/overview.png");
                    let recalled = shared.join("projections/query-004.png");
                    assert_eq!(fs::read(&original).unwrap(), fs::read(&recalled).unwrap());
                    let transport = shared.join("projections/query-004.transport.png");
                    let transport = if transport.is_file() {
                        transport
                    } else {
                        recalled
                    };
                    assert_eq!(
                        attachments[0],
                        format!(
                            "data:image/png;base64,{}",
                            base64(&fs::read(transport).unwrap())
                        )
                    );
                    let reference = json!({"kind":"cad_region","receipt_id":visual_receipt});
                    json!({"type":"level_schedule","subject":"building","subject_references":[reference],"levels":[{"level_id":"fixture-level","elevation_mm":0,"elevation_basis":"adjustable_assumption","plan_reference":reference}]})
                }
            };
            let response=json!({"object":"chat.completion","id":format!("fixture-{turn}"),"model":"cad-reference-set-fixture","choices":[{"index":0,"message":{"role":"assistant","content":decision.to_string()},"finish_reason":"stop"}],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}}).to_string();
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
    fixture_finished.store(true, std::sync::atomic::Ordering::Release);
    server.join().unwrap();
    assert_eq!(result["provider_report"]["provider_boundary_attempts"], 8);
    let receipts = result["provider_report"]["provider_http_receipts"]
        .as_array()
        .unwrap();
    assert!(receipts.iter().all(|r| r["request_image_count"] == 1));
    assert_eq!(
        receipts[2]["initial_overview_omitted_current_crop_retained"],
        true
    );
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
    // Two copied visuals (selected crop and recalled overview), plus two
    // explicitly requested native ROI pages. Metadata/axis recall reparses none.
    assert_eq!(real_queries, 4);
    assert!(!fs::read_dir(root.join("projections"))
        .unwrap()
        .filter_map(|e| e.ok())
        .any(|e| e.file_name().to_string_lossy().starts_with("zoom-")));
    assert_eq!(digest(&source), source_sha);
    assert!(root.join("projections/query-001.png").is_file());
    assert_eq!(
        digest(&root.join("projections/reference-set.manifest.json")),
        digest(&manifest_path)
    );
    println!(
        "actual reference set ID, exact source PNG, optional ROI and axes, proof {}",
        root.display()
    );
}
