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
    let server = std::thread::spawn(move || {
        for turn in 0..4 {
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
            let req: Value = serde_json::from_slice(&body).unwrap();
            let content = req["messages"][1]["content"].as_array().unwrap();
            let frame: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(frame["original"], "帮我建模");
            assert_eq!(frame["cad_drawing"]["source_units"], "Unitless");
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
            assert_eq!(images.len(), initial.len() + usize::from(turn > 0));
            if turn > 0 {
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
            let decision = if turn < 3 {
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
                json!({"type":"call","tool":"component_layout","arguments":layout,"finish_if_prepared":true})
            };
            let body=json!({"object":"chat.completion","id":format!("fixture-{turn}"),"model":"cad-architecture-fixture","choices":[{"index":0,"message":{"role":"assistant","content":decision.to_string()},"finish_reason":"stop"}],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}}).to_string();
            write!(s,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        }
    });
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
    assert_eq!(r["native_report"]["provider_boundary_attempts"], 4);
    assert_eq!(r["native_report"]["total_reported_tokens"], 520);
    assert_eq!(
        r["native_report"]["native_draft"]["actual_occurrence_bounds_checked"],
        4
    );
    assert!(root.join("draft/document/master.checkpoint.json").is_file());
    assert_eq!(hash(&source), source_sha);
    server.join().unwrap();
    println!(
        "Actual native DWG region visual concept: {}",
        root.display()
    );
}
