//! Real public source queries, localhost protocol, model-visible compaction and old-row recall.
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
#[ignore = "actual public native query + localhost frame and receipt recall; no paid provider"]
fn actual_cad_context_compaction_and_old_row_recall() {
    let path = |k| PathBuf::from(std::env::var_os(k).expect(k));
    let native = path("TOMOAI_CAD_ARCH_NATIVE");
    let source = path("TOMOAI_PUBLIC_DWG");
    let curl = path("TOMOAI_COMPAT_CURL");
    let source_sha = digest(&source);
    let native_sha = digest(&native);
    let root = std::env::temp_dir().join(format!(
        "tomoai-cad-recall-{}-{}",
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
        "cad-context-fixture",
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
        let mut old_page = Value::Null;
        let mut old_id = Value::Null;
        let mut exact_region = Value::Null;
        let mut before = 0usize;
        let mut after = 0usize;
        for turn in 0..4 {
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
                    let regions = frame["cad_drawing"]["navigation_regions"]
                        .as_array()
                        .unwrap();
                    exact_region = regions
                        .iter()
                        .max_by_key(|r| r["ink_pixels"].as_u64().unwrap_or(0))
                        .unwrap()["region_xy"]
                        .clone();
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"source_annotations","region_xy":exact_region,"limit":96}})
                }
                1 => {
                    let obs = observations
                        .iter()
                        .find(|r| r["status"] == "cad_region_observed")
                        .unwrap();
                    old_page = obs["result"].clone();
                    old_id = obs["receipt_id"].clone();
                    assert!(old_page["rows"].as_array().unwrap().len() >= 64);
                    let next = old_page["next_offset"].as_u64().unwrap();
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"source_annotations","region_xy":exact_region,"offset":next,"limit":96}})
                }
                2 => {
                    let old = observations
                        .iter()
                        .find(|r| r["receipt_id"] == old_id)
                        .unwrap();
                    assert_eq!(old["result"]["source_rows_compacted"], true);
                    assert!(old["result"].get("rows").is_none());
                    assert!(old["result"]["row_index_summary"]
                        .as_array()
                        .is_some_and(|a| !a.is_empty()));
                    assert_eq!(old["result"]["original_row_index_range"][0], 1);
                    assert_eq!(
                        old["result"]["original_row_index_range"][1],
                        old_page["returned"]
                    );
                    assert!(observations.iter().any(|r| r["receipt_id"] != old_id
                        && r["status"] == "cad_region_observed"
                        && r["result"]["rows"]
                            .as_array()
                            .is_some_and(|a| a.len() >= 64)));
                    let mut uncompact = frame.clone();
                    let old = uncompact["observations"]
                        .as_array_mut()
                        .unwrap()
                        .iter_mut()
                        .find(|r| r["receipt_id"] == old_id)
                        .unwrap();
                    old["result"] = old_page.clone();
                    uncompact
                        .as_object_mut()
                        .unwrap()
                        .remove("cad_context_compaction");
                    before = serde_json::to_vec(&uncompact).unwrap().len();
                    after = text.len();
                    assert!(
                        before > after + 20000,
                        "expected actual prior page saving: {before} vs {after}"
                    );
                    json!({"type":"call","tool":"cad_region","arguments":{"kind":"recall_observation","receipt_id":old_id,"row_indexes":[1,2]}})
                }
                _ => {
                    let recall = observations
                        .iter()
                        .find(|r| r["status"] == "cad_region_recalled")
                        .unwrap();
                    let result = &recall["result"];
                    assert_eq!(result["state"], "available");
                    assert_eq!(result["original_receipt_id"], old_id);
                    for i in 0..2 {
                        assert_eq!(result["selected_rows"][i]["row_index"], i + 1);
                        assert_eq!(result["selected_rows"][i]["row"], old_page["rows"][i]);
                    }
                    let reference = json!({"kind":"cad_region","receipt_id":old_id,"row_index":1});
                    json!({"type":"level_schedule","subject":"building","subject_references":[reference],"levels":[{"level_id":"fixture-level","elevation_mm":0,"elevation_basis":"adjustable_assumption","elevation_references":[reference]}]})
                }
            };
            let response=json!({"object":"chat.completion","id":format!("fixture-{turn}"),"model":"cad-context-fixture","choices":[{"index":0,"message":{"role":"assistant","content":decision.to_string()},"finish_reason":"stop"}],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}}).to_string();
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",response.len(),response).unwrap();
        }
        fs::write(shared.join("measured-frame-bytes.json"),serde_json::to_vec(&json!({"before_reconstructed_from_actual_original_page":before,"actual_compact_provider_frame_bytes":after,"token_usage_fixture_only":true})).unwrap()).unwrap();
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
    assert_eq!(result["provider_report"]["provider_boundary_attempts"], 4);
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
    assert_eq!(
        result["level_schedule"]["levels"][0]["elevation_reference_integrity_verified"],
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
    println!(
        "actual CAD recall no native requery; original ledger reference kept; measured {}",
        fs::read_to_string(root.join("measured-frame-bytes.json")).unwrap()
    );
}
