use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use tomoai_core::construction_knowledge::{
    catalog::{LocalCatalog, PinnedBatch},
    KnowledgeIndex,
};

fn digest(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn collect(p: &Path, ext: &str, files: &mut Vec<PathBuf>) {
    for item in std::fs::read_dir(p).unwrap() {
        let p = item.unwrap().path();
        if p.is_dir() {
            collect(&p, ext, files);
        } else if p.extension().and_then(|x| x.to_str()) == Some(ext) {
            files.push(p);
        }
    }
}
fn cards() -> Vec<(Vec<u8>, String)> {
    let mut paths = vec![];
    collect(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("knowledge/cards"),
        "jsonl",
        &mut paths,
    );
    paths.sort();
    paths
        .iter()
        .map(|p| {
            let b = std::fs::read(p).unwrap();
            let pin = digest(&b);
            (b, pin)
        })
        .collect()
}
fn inputs(b: &[(Vec<u8>, String)]) -> Vec<PinnedBatch<'_>> {
    b.iter()
        .map(|(bytes, sha256)| PinnedBatch { bytes, sha256 })
        .collect()
}
#[test]
fn all_actual_original_cards_and_models_are_locally_bound_without_formal_authority() {
    let b = cards();
    assert_eq!(b.len(), 20);
    let mut inps = inputs(&b);
    let catalog = LocalCatalog::from_pinned_batches(&inps).expect("typed original cards");
    assert_eq!(catalog.card_count(), 568);
    let summary = catalog.migration_summary();
    // Counts independently derived from original declarations, not inferred facts.
    assert_eq!(summary["rights_unknown_cards"], 568);
    assert_eq!(
        summary["declaration_counts"],
        json!({
            "edition_null":47,"year_null":21,"publisher_null":21,"isbn_null":132,"figure_null":202,"pdf_page_null":0,
            "application_materials_empty":103,"construction_order_empty":337,"geometric_limits_empty":62,"duplicate_raw_tag_count":3,
            "qualified_parameter_count":1,"degenerate_typical_ranges":28,"unresolved_alternate_scopes":1,"component_parameter_interpretation_count":55,
            "quantity_unspecified":1311,"relation_normal_null":1061,"relation_contact_null":0,"relation_gap_null":0
        })
    );
    assert_eq!(catalog.receipt()["formal_library_admitted"], false);
    inps.reverse();
    assert_eq!(
        catalog.receipt(),
        LocalCatalog::from_pinned_batches(&inps).unwrap().receipt()
    );
    for (raw, _) in &b {
        assert!(KnowledgeIndex::ingest_jsonl(raw).is_err());
    }
    let mut manifests = vec![];
    collect(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("knowledge/cards"),
        "json",
        &mut manifests,
    );
    let mut n = 0;
    let mut schematic = 0;
    for p in manifests
        .into_iter()
        .filter(|p| p.file_name().unwrap() == "manifest.json")
    {
        let m = std::fs::read(&p).unwrap();
        let sha = digest(&m);
        let v: Value = serde_json::from_slice(&m).unwrap();
        for item in v["items"].as_array().unwrap() {
            let id = item["card_id"].as_str().unwrap();
            let asset = std::fs::read(
                p.parent()
                    .unwrap()
                    .join(item["model_file"].as_str().unwrap()),
            )
            .unwrap();
            let asset_pin = digest(&asset);
            let loc = catalog
                .locate_declared_model(
                    id,
                    PinnedBatch {
                        bytes: &m,
                        sha256: &sha,
                    },
                )
                .unwrap();
            assert_eq!(loc["producer_declared_model_sha256"], asset_pin);
            assert_eq!(loc["actual_model_bytes_verified"], false);
            let row = catalog.lookup_card_id(id).unwrap();
            let r = catalog
                .bind_model(
                    id,
                    PinnedBatch {
                        bytes: &m,
                        sha256: &sha,
                    },
                    PinnedBatch {
                        bytes: &asset,
                        sha256: &asset_pin,
                    },
                )
                .unwrap_or_else(|e| panic!("card {id}: {}", e.message));
            assert_eq!(r["card_raw_record_sha256"], row["raw_record_sha256"]);
            assert_eq!(r["selected_model_sha256"], asset_pin);
            assert_eq!(r["native_readback_verified"], false);
            assert_eq!(r["public_redistribution_authorized"], false);
            assert_eq!(r["execution_authorized"], false);
            schematic += usize::from(r["declared_scope"] == "schematic");
            n += 1;
        }
    }
    assert_eq!(n, 24);
    assert_eq!(schematic, 1);
    assert!(catalog.lookup_card_id("no-such-card").is_err());
}
#[test]
fn mutations_remain_refused_and_unknown_fields_not_promoted() {
    let b = cards();
    let input = inputs(&b);
    let first = input[0];
    assert!(LocalCatalog::from_pinned_batches(&[first, first]).is_err());
    assert!(LocalCatalog::from_pinned_batches(&[PinnedBatch {
        bytes: first.bytes,
        sha256: &"0".repeat(64)
    }])
    .is_err());
    let line = first.bytes.split(|x| *x == b'\n').next().unwrap();
    let mut v: Value = serde_json::from_slice(line).unwrap();
    let check = |v: &Value| {
        let raw = serde_json::to_vec(v).unwrap();
        let pin = digest(&raw);
        LocalCatalog::from_pinned_batches(&[PinnedBatch {
            bytes: &raw,
            sha256: &pin,
        }])
    };
    v["source"]["rights_status"] = json!("permission_original_summary");
    assert!(check(&v).is_err());
    v["source"].as_object_mut().unwrap().remove("rights_status");
    v["relations"][0]["from_role"] = json!("missing-role");
    assert!(check(&v).is_err());
    let c = LocalCatalog::from_pinned_batches(&input).unwrap();
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("knowledge/cards/Fundamentals of Building Construction/models/manifest.json");
    let raw = std::fs::read(&p).unwrap();
    let pin = digest(&raw);
    let bad_model = b"not a model";
    let bad_pin = digest(bad_model);
    assert!(c
        .bind_model(
            "fbc5-veneer-cavity",
            PinnedBatch {
                bytes: &raw,
                sha256: &pin
            },
            PinnedBatch {
                bytes: bad_model,
                sha256: &bad_pin
            }
        )
        .is_err());
    let actual = std::fs::read(p.parent().unwrap().join("fbc5-veneer-cavity.3dm")).unwrap();
    let actual_pin = digest(&actual);
    let mut source_mismatch: Value = serde_json::from_slice(&raw).unwrap();
    source_mismatch["items"][0]["source"]["printed_page"] = json!("synthetic-not-original");
    let m = serde_json::to_vec(&source_mismatch).unwrap();
    let mp = digest(&m);
    assert!(c
        .bind_model(
            "fbc5-veneer-cavity",
            PinnedBatch {
                bytes: &m,
                sha256: &mp
            },
            PinnedBatch {
                bytes: &actual,
                sha256: &actual_pin
            }
        )
        .is_err());
    source_mismatch = serde_json::from_slice(&raw).unwrap();
    source_mismatch["items"][0]["role_layers"]["nonexistent-role"] = json!("declared-layer");
    let m = serde_json::to_vec(&source_mismatch).unwrap();
    let mp = digest(&m);
    assert!(c
        .bind_model(
            "fbc5-veneer-cavity",
            PinnedBatch {
                bytes: &m,
                sha256: &mp
            },
            PinnedBatch {
                bytes: &actual,
                sha256: &actual_pin
            }
        )
        .is_err());
}

#[test]
fn local_tools_scope_exact_multilingual_tags_and_selected_actual_model_bytes() {
    use tomoai_core::construction_knowledge::catalog::local_mcp::*;
    let b = cards();
    let input = inputs(&b);
    let c = LocalCatalog::from_pinned_batches(&input).unwrap();
    let mut candidate = None;
    for (raw, _) in &b {
        for l in raw.split(|x| *x == b'\n').filter(|l| !l.is_empty()) {
            let v: Value = serde_json::from_slice(l).unwrap();
            if let Some(tag) = v["tags"]
                .as_array()
                .unwrap()
                .iter()
                .find_map(|t| t.as_str().filter(|s| !s.is_ascii()))
            {
                candidate = Some((v["card_id"].as_str().unwrap().to_owned(), tag.to_owned()));
                break;
            }
        }
        if candidate.is_some() {
            break;
        }
    }
    let (other, tag) = candidate.expect("actual multilingual source tag");
    let first = "fbc5-veneer-cavity";
    let second = "fbc5-shaft-stud";
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("knowledge/cards/Fundamentals of Building Construction/models/manifest.json");
    let m = std::fs::read(&p).unwrap();
    let mp = digest(&m);
    let manifest = PinnedBatch {
        bytes: &m,
        sha256: &mp,
    };
    let asset = std::fs::read(p.parent().unwrap().join("fbc5-veneer-cavity.3dm")).unwrap();
    let ap = digest(&asset);
    let choices = [
        ManifestSelection {
            card_id: first,
            manifest,
        },
        ManifestSelection {
            card_id: second,
            manifest,
        },
    ];
    let selected = [AssetSelection {
        card_id: first,
        selected_asset: PinnedBatch {
            bytes: &asset,
            sha256: &ap,
        },
    }];
    let visible = vec![first.to_owned(), second.to_owned(), other.clone()];
    let t = LocalCatalogTools::new(&c, &visible, &choices, &selected).unwrap();
    let call = |tool: &str, arg: Value| t.call(tool, &serde_json::to_vec(&arg).unwrap());
    let hits = call(SEARCH_TOOL, json!({"tags":[tag],"limit":8})).unwrap();
    assert!(hits["matches"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["card_id"] == other));
    assert_eq!(hits["model_egress_authorized"], false);
    assert!(call(LOOKUP_TOOL, json!({"card_id":"not-visible"})).is_err());
    assert!(call(LOOKUP_TOOL, json!({"card_id":first,"approve":true})).is_err());
    assert!(t
        .call(
            LOOKUP_TOOL,
            b"{\"card_id\":\"fbc5-veneer-cavity\",\"card_id\":\"fbc5-shaft-stud\"}"
        )
        .is_err());
    let loc = call(LOCATE_TOOL, json!({"card_id":first})).unwrap();
    assert_eq!(loc["actual_model_bytes_verified"], false);
    let bound = call(BIND_TOOL, json!({"card_id":first,"asset_sha256":ap})).unwrap();
    assert_eq!(bound["selected_model_sha256"], ap);
    assert_eq!(bound["native_readback_verified"], false);
    assert!(call(
        BIND_TOOL,
        json!({"card_id":first,"asset_sha256":"0".repeat(64)})
    )
    .is_err());
    assert!(call(
        BIND_TOOL,
        json!({"card_id":first,"asset_sha256":ap,"path":"not-authorized"})
    )
    .is_err());
    let no_asset = call(
        BIND_TOOL,
        json!({"card_id":second,"asset_sha256":"0".repeat(64)}),
    )
    .unwrap();
    assert_eq!(no_asset["state"], "host_selected_model_bytes_unavailable");
    assert_eq!(no_asset["model_bytes_verified"], false);
    assert_eq!(tool_descriptors().len(), 4);

    // Actual local bounded stdio carrier with the same immutable catalog and
    // selected producer bytes; no provider or external model session.
    let mut stdio =
        LocalCatalogStdio::new(LocalCatalogTools::new(&c, &visible, &choices, &selected).unwrap());
    let req = |id: usize, method: &str, params: Value| json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
    let frames = vec![
        req(1, "tools/list", json!({})),
        req(
            2,
            "initialize",
            json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"local-test","version":"1"}}),
        ),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        req(3, "tools/list", json!({})),
        req(
            4,
            "tools/call",
            json!({"name":LOCATE_TOOL,"arguments":{"card_id":first}}),
        ),
        req(
            5,
            "tools/call",
            json!({"name":BIND_TOOL,"arguments":{"card_id":first,"asset_sha256":ap}}),
        ),
        req(6, "tools/call", json!({"name":"tomoai_ask","arguments":{}})),
        req(
            7,
            "tools/call",
            json!({"name":LOOKUP_TOOL,"arguments":{"card_id":first,"approved":true}}),
        ),
    ];
    let wire = frames
        .iter()
        .map(|x| format!("{}\n", x))
        .collect::<String>();
    let mut out = Vec::new();
    assert_eq!(
        stdio
            .serve(std::io::Cursor::new(wire.as_bytes()), &mut out)
            .unwrap(),
        0
    );
    let r = std::str::from_utf8(&out)
        .unwrap()
        .lines()
        .map(|x| serde_json::from_str::<Value>(x).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(r.len(), 7);
    assert_eq!(r[0]["error"]["code"], -32002);
    assert_eq!(r[1]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(r[2]["result"]["tools"].as_array().unwrap().len(), 4);
    assert_eq!(
        r[3]["result"]["structuredContent"]["actual_model_bytes_verified"],
        false
    );
    assert_eq!(
        r[4]["result"]["structuredContent"]["selected_model_sha256"],
        ap
    );
    assert_eq!(r[5]["error"]["code"], -32602);
    assert_eq!(r[6]["result"]["isError"], true);
    let mut refused = Vec::new();
    assert_eq!(
        stdio
            .serve(std::io::Cursor::new(vec![b'x'; 65_537]), &mut refused)
            .unwrap(),
        2
    );
    assert!(refused.is_empty());
}
