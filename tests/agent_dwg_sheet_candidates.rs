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
                            &fs::read(shared.join("projections/query-002.transport.png")).unwrap()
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
    assert_eq!(real_queries, 2);
    assert_eq!(digest(&source), source_sha);
    assert!(root.join("projections/query-002.png").is_file());
    println!(
        "actual title lookup and one native visual crop, proof {}",
        root.display()
    );
}
