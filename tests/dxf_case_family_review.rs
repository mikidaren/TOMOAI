//! Real owner host protocol on previously prepared generic case evidence.
//! No paid requests, no fixture-specific geometry coordinates.
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};
use tomoai_core::{
    agent_provider::compatible::{CompatibleConfig, CompatibleHost, CompatibleProvider},
    dxf_case_family_review::review_registered_case_families,
};
fn hash(p: &Path) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(fs::read(p).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
#[test]
#[ignore = "actual previously prepared generic case and local HTTP/native carriers"]
fn actual_registered_case_natural_language_owner_approval() {
    let prior = PathBuf::from(std::env::var_os("TOMOAI_A6_FAMILY_PRIOR_SUMMARY").unwrap());
    let prior_sha = hash(&prior);
    let before: Value = serde_json::from_slice(&fs::read(&prior).unwrap()).unwrap();
    let old_cp = PathBuf::from(before["native_head"]["checkpoint_path"].as_str().unwrap());
    let old_cp_sha = hash(&old_cp);
    let root = PathBuf::from(std::env::var_os("TOMOAI_A6_COMPAT_CASE_FAMILY_OUT").unwrap());
    let curl = PathBuf::from(std::env::var_os("TOMOAI_COMPAT_CURL").unwrap());
    let prompt="Review the actual source railing, prepare a proposal using a nominal ground datum and adjustable 1100 mm height. Do not apply it.";
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let mut choice = Value::Null;
        for n in 0..3 {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(60)))
                .unwrap();
            let mut reader = BufReader::new(socket.try_clone().unwrap());
            let mut length = None;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = Some(v.trim().parse::<usize>().unwrap());
                }
            }
            let mut bytes = vec![0; length.unwrap()];
            reader.read_exact(&mut bytes).unwrap();
            let wire: Value = serde_json::from_slice(&bytes).unwrap();
            let frame: Value =
                serde_json::from_str(wire["messages"][1]["content"].as_str().unwrap()).unwrap();
            assert_eq!(frame["original"], prompt);
            assert_eq!(frame["offers"].as_array().unwrap().len(), 1);
            assert_eq!(frame["offers"][0]["tool"], "registered_source_families");
            assert!(!frame.to_string().contains("host-request.json"));
            assert!(!frame.to_string().contains("master.checkpoint.json"));
            let args = match n {
                0 => json!({"operation":"catalog","limit":64}),
                1 => {
                    let scopes = frame["latest_catalog"]["scopes"].as_array().unwrap();
                    let options = scopes
                        .iter()
                        .filter(|s| {
                            s["source_id"] == "architectural"
                                && s["nominal_registration_state"] == "actual_nominal_mapping"
                        })
                        .flat_map(|s| {
                            s["railing_candidates"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter(|c| c["point_count"].as_u64().unwrap_or(0) > 2)
                                .map(move |c| (s, c))
                        })
                        .collect::<Vec<_>>();
                    let [(scope, rail)] = options.as_slice() else {
                        panic!("actual unique registered rail candidate required")
                    };
                    choice = json!({"kind":"railing","source_id":scope["source_id"],"scope_id":scope["scope_id"],"candidate_id":rail["candidate_id"],"basis_note":"Owner-requested nominal ground and adjustable guard height, not measured.","controls":{"key":"reviewed-guard","group":"level_0","source_path_interpreted_as_centerline":true,"registered_origin_mm":[0,0,0],"base_mm":0,"height_mm":1100,"max_post_spacing_mm":1200,"post_size_mm":60,"handrail_width_mm":70,"handrail_height_mm":45,"post_material":"steel","handrail_material":"steel","edge_role":"other_edge","infill":{"kind":"none"}}});
                    json!({"operation":"inspect","source_id":scope["source_id"],"scope_id":scope["scope_id"]})
                }
                _ => {
                    assert_eq!(
                        frame["latest_scope"]["actual_scope"]["scope_id"],
                        choice["scope_id"]
                    );
                    assert!(frame["latest_scope"]["actual_scope"]
                        ["registered_candidate_placements"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|x| x["rail_candidate_id"] == choice["candidate_id"]));
                    json!({"operation":"prepare","recipe_base":{"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":"case-compatible-owner-review","evidence":{"kind":"explicit_concept"},"materials":[{"key":"steel","rgb":[110,110,110]}],"prototypes":[],"instances":[]},"selections":[choice]})
                }
            };
            let answer =
                json!({"type":"call","tool":"registered_source_families","arguments":args});
            let chunk = json!({"object":"chat.completion.chunk","id":format!("case-family-{n}"),"model":"fixture","choices":[{"index":0,"delta":{"content":answer.to_string()},"finish_reason":"stop"}]});
            let usage = json!({"object":"chat.completion.chunk","id":format!("case-family-{n}"),"model":"fixture","choices":[],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}});
            let body = format!("data: {chunk}\n\ndata: {usage}\n\ndata: [DONE]\n\n");
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\n{}",body.len(),body).unwrap();
        }
    });
    let mut host = CompatibleHost::new(
        CompatibleConfig::new(CompatibleProvider::Local { port }, "fixture", None, 120)
            .unwrap()
            .with_max_task_tokens(200_000)
            .unwrap(),
        curl.clone(),
        hash(&curl),
        true,
        Default::default(),
    )
    .unwrap();
    assert!(
        review_registered_case_families(&mut host, prompt, &prior, &prior_sha, &root, false)
            .is_err()
    );
    assert!(!root.exists());
    let mut pending =
        review_registered_case_families(&mut host, prompt, &prior, &prior_sha, &root, true)
            .unwrap();
    server.join().unwrap();
    assert_eq!(
        pending.receipt["state"], "awaiting_isolated_draft_approval",
        "{}",
        pending.receipt
    );
    assert_eq!(pending.receipt["provider_boundary_attempts"], 3);
    assert_eq!(pending.receipt["actual_remote_model_calls"], 0);
    assert_eq!(pending.receipt["reported_tokens"], 390);
    assert_eq!(
        pending.approve(false).unwrap()["native_geometry_written"],
        false
    );
    assert!(!root.join("family-stage").exists());
    let actual = pending.approve(true).unwrap();
    assert_eq!(
        actual["state"], "source_bound_partial_ifc_ready",
        "{actual}"
    );
    assert_eq!(actual["native_head"]["logical_component_count"], 3);
    assert_eq!(actual["native_head"]["native_occurrence_count"], 19);
    assert_eq!(
        actual["ifc"]["receipt"]["native_receipt"]["complete_scene_export"],
        true
    );
    assert_eq!(actual["apply_performed"], false);
    assert!(pending.approve(true).is_err());
    assert_eq!(hash(&old_cp), old_cp_sha);
    assert_eq!(hash(&prior), prior_sha);
}
