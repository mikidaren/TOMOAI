//! Actual retained elevation labels and optional unknown via local provider protocol.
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
#[test]
#[ignore = "actual native located elevations + public no-label case, no paid provider"]
fn actual_elevation_candidates_deduplicate_original_receipts() {
    run_fixture("TOMOAI_ELEVATION_DWG", true);
    run_fixture("TOMOAI_PUBLIC_DWG", false);
}
fn run_fixture(source_key: &str, located: bool) {
    let path = |k| PathBuf::from(std::env::var_os(k).expect(k));
    let native = path("TOMOAI_CAD_ARCH_NATIVE");
    let source = path(source_key);
    let curl = path("TOMOAI_COMPAT_CURL");
    let source_sha = digest(&source);
    let native_sha = digest(&native);
    let root = std::env::temp_dir().join(format!(
        "tomoai-elev-candidates-{}-{}",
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
        "cad-elevation-fixture",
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
        let mut region = Value::Null;
        let mut original = Value::Null;
        let mut receipt = Value::Null;
        let turns = if located { 4 } else { 3 };
        for turn in 0..turns {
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
                    assert!(frame["elevation_candidate_rule"].is_string());
                    region = frame["cad_drawing"]["presentation_bounds_xy"].clone();
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"source_elevations","region_xy":region,"limit":64}})
                }
                1 => {
                    let o = observations
                        .iter()
                        .find(|o| o["result"]["evidence_kind"] == "elevations")
                        .expect("actual source_elevations receipt");
                    original = o["result"].clone();
                    receipt = o["receipt_id"].clone();
                    if located {
                        assert!(
                            original["returned"].as_u64().unwrap() >= 2,
                            "generic native fixture needs distinct actual repeated elevations"
                        );
                        json!({"type":"call","tool":"cad_region","arguments":{"kind":"source_elevations","region_xy":region,"limit":1}})
                    } else {
                        assert_eq!(original["returned"], 0);
                        json!({"type":"call","tool":"cad_region","arguments":{"kind":"elevation_candidates"}})
                    }
                }
                2 if located => {
                    let other = observations
                        .iter()
                        .find(|o| {
                            o["receipt_id"] != receipt
                                && o["result"]["evidence_kind"] == "elevations"
                        })
                        .expect("overlapping second real query");
                    assert_eq!(other["result"]["rows"][0], original["rows"][0]);
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"elevation_candidates"}})
                }
                _ => {
                    let o = observations
                        .iter()
                        .find(|o| o["result"]["schema"] == "tomoai.cad-elevation-candidates/1")
                        .expect("actual elevation candidate result");
                    let r = &o["result"];
                    assert_eq!(r["measurement_verified"], false);
                    assert_eq!(r["floor_count_verified"], false);
                    assert_eq!(r["automatic_selection"], false);
                    assert_eq!(r["drafting_allowed_without_candidate"], true);
                    if located {
                        let groups = r["candidates"].as_array().unwrap();
                        let group=groups.iter().find(|g|g["distinct_source_occurrence_count"].as_u64().unwrap_or(0)>=2).expect("same raw label/suffix from two independently located real source rows");
                        assert_eq!(group["floor_role"], "unknown");
                        assert!(r["duplicate_query_rows"].as_u64().unwrap_or(0) >= 1);
                        for occ in group["occurrence_examples"].as_array().unwrap() {
                            let reference = occ["references"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .find(|r| r[0] == receipt)
                                .unwrap();
                            let row =
                                &original["rows"][reference[1].as_u64().unwrap() as usize - 1];
                            assert_eq!(
                                occ["source_handle_path_hex"],
                                row["source_handle_path_hex"]
                            );
                            assert_eq!(
                                occ["raw_source_anchor_xyz"],
                                row["decoded_annotation"]["source_world_anchor"]
                            );
                            assert_eq!(
                                group["raw_label"],
                                row["decoded_annotation"]["elevation_source"]["label"]
                            );
                            assert_eq!(
                                group["raw_suffix"],
                                row["decoded_annotation"]["elevation_source"]["suffix"]
                            );
                            assert_eq!(
                                occ["nearby_title_candidate"]["semantic_role_verified"],
                                false
                            );
                        }
                    } else {
                        assert_eq!(r["state"], "no_located_labels_in_retained_pages");
                        assert_eq!(r["distinct_source_occurrences"], 0);
                        assert_eq!(r["candidates"], json!([]));
                    }
                    fs::write(
                        shared.join("elevation-candidate-proof.json"),
                        serde_json::to_vec(r).unwrap(),
                    )
                    .unwrap();
                    json!({"type":"level_schedule","subject":"building","levels":[{"level_id":"fixture-level","elevation_mm":0,"elevation_basis":"adjustable_assumption"}]})
                }
            };
            let response=json!({"object":"chat.completion","id":format!("fixture-{turn}"),"model":"cad-elevation-fixture","choices":[{"index":0,"message":{"role":"assistant","content":decision.to_string()},"finish_reason":"stop"}],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}}).to_string();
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
    assert_eq!(
        result["provider_report"]["provider_boundary_attempts"],
        if located { 4 } else { 3 }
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
    let real_queries = fs::read_dir(root.join("projections"))
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.starts_with("query-") && n.ends_with(".json")
        })
        .count();
    assert_eq!(real_queries, if located { 2 } else { 1 });
    assert_eq!(digest(&source), source_sha);
    println!(
        "actual elevation candidate summary, no additional native query, proof {}",
        root.display()
    );
}
