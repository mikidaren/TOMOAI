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
    // Frozen original-book fixture, independent of later authored families.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("knowledge/cards");
    let mut paths: Vec<_> = [
        "Architects Data/cards-01.jsonl",
        "Architects Handbook of Construction Detailing/cards-01.jsonl",
        "Architectural Detailing/cards-01.jsonl",
        "Architectural Material Detail Structure/cards-01.jsonl",
        "Building Construction Illustrated/cards-01.jsonl",
        "Building Openings Construction Manual/cards-01.jsonl",
        "Building Openings Construction Manual/cards-02.jsonl",
        "Building Structures/cards-01.jsonl",
        "Constructing Architecture/cards-01.jsonl",
        "DETAIL/2022-06/cards-01.jsonl",
        "DETAIL/2024-11/cards-01.jsonl",
        "DETAIL/2025-01-02/cards-01.jsonl",
        "Facade Construction Manual/cards-01.jsonl",
        "Fundamentals of Building Construction/cards-01.jsonl",
        "Interior Detailing/cards-01.jsonl",
        "Structure Systems/cards-01.jsonl",
        "Structure as Architecture/cards-01.jsonl",
        "Structure as Space/cards-01.jsonl",
        "建筑构造设计-上/cards-01.jsonl",
        "构造设计-下/cards-01.jsonl",
    ]
    .iter()
    .map(|p| root.join(p))
    .collect();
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
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("knowledge/cards");
    let manifests = [
        "Architects Handbook of Construction Detailing/models/manifest.json",
        "Architectural Detailing/models/manifest.json",
        "Architectural Material Detail Structure/models/manifest.json",
        "Building Construction Illustrated/models/manifest.json",
        "Building Openings Construction Manual/models/manifest.json",
        "Building Structures/models/manifest.json",
        "Constructing Architecture/models/manifest.json",
        "DETAIL/2022-06/models/manifest.json",
        "DETAIL/2024-11/models/manifest.json",
        "DETAIL/2025-01-02/models/manifest.json",
        "Facade Construction Manual/models/manifest.json",
        "Fundamentals of Building Construction/models/manifest.json",
        "Interior Detailing/models/manifest.json",
        "Structure as Space/models/manifest.json",
        "建筑构造设计-上/models/manifest.json",
        "构造设计-下/models/manifest.json",
    ];
    let mut n = 0;
    let mut schematic = 0;
    for p in manifests.iter().map(|p| root.join(p)) {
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

// The authored families extend the corpus without changing frozen book statistics.
// Exercise every published topic's real cards, manifests, sidecars and asset bytes.
#[test]
fn independently_authored_families_bind_actual_cards_and_sidecar_bytes() {
    use std::collections::{BTreeMap, BTreeSet};
    use tomoai_core::construction_cad_sidecar::quarantine_local;
    use tomoai_core::construction_knowledge::local_review::review_local_cards;

    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("knowledge/cards/Architectural Parametric Assemblies");
    let mut volumes = Vec::new();
    collect(&root, "jsonl", &mut volumes);
    volumes.sort();
    assert!(volumes
        .iter()
        .any(|p| p == &root.join("Stair and Landing/cards-01.jsonl")));
    let mut all_ids = BTreeSet::new();
    for path in volumes {
        let topic = path.parent().unwrap();
        let raw = std::fs::read(&path).unwrap();
        let pin = digest(&raw);
        let reviewed = review_local_cards(&raw, &pin).unwrap();
        let cards: BTreeMap<String, Value> = raw
            .split(|b| *b == b'\n')
            .filter(|l| !l.is_empty())
            .map(|line| {
                let v: Value = serde_json::from_slice(line).unwrap();
                let id = v["card_id"].as_str().unwrap().to_owned();
                assert!(all_ids.insert(id.clone()));
                (id, v)
            })
            .collect();
        assert!(!cards.is_empty());
        let reviewed = serde_json::to_value(reviewed).unwrap();
        assert_eq!(reviewed["cards"], cards.len());
        assert_eq!(reviewed["formal_library_admitted"], false);
        let catalog = LocalCatalog::from_pinned_batches(&[PinnedBatch {
            bytes: &raw,
            sha256: &pin,
        }])
        .unwrap();
        assert_eq!(catalog.card_count(), cards.len());
        let mut manifests = Vec::new();
        collect(&topic.join("models"), "json", &mut manifests);
        let mut bound = BTreeSet::new();
        for path in manifests
            .iter()
            .filter(|p| p.file_name().unwrap() == "manifest.json")
        {
            let dir = path.parent().unwrap();
            let bytes = std::fs::read(path).unwrap();
            let manifest_pin = digest(&bytes);
            let manifest: Value = serde_json::from_slice(&bytes).unwrap();
            for item in manifest["items"].as_array().unwrap() {
                let id = item["card_id"].as_str().unwrap();
                assert!(bound.insert(id.to_owned()));
                let card = &cards[id];
                let asset = std::fs::read(dir.join(item["model_file"].as_str().unwrap())).unwrap();
                let asset_pin = digest(&asset);
                assert_eq!(item["verification"]["sha256"], asset_pin);
                assert_eq!(item["verification"]["bytes"], asset.len());
                let binding = catalog
                    .bind_model(
                        id,
                        PinnedBatch {
                            bytes: &bytes,
                            sha256: &manifest_pin,
                        },
                        PinnedBatch {
                            bytes: &asset,
                            sha256: &asset_pin,
                        },
                    )
                    .unwrap();
                assert_eq!(binding["selected_model_sha256"], asset_pin);
                assert_eq!(binding["native_readback_verified"], false);
                assert_eq!(binding["execution_authorized"], false);
                let link_bytes = std::fs::read(
                    dir.join(
                        item["sidecar"]
                            .as_str()
                            .or_else(|| item["sidecar_file"].as_str())
                            .unwrap(),
                    ),
                )
                .unwrap();
                assert_eq!(item["sidecar_sha256"], digest(&link_bytes));
                let link: Value = serde_json::from_slice(&link_bytes).unwrap();
                let receipt = quarantine_local(&link_bytes, &asset).unwrap();
                assert_eq!(receipt["state"], "quarantined_card_reference_unverified");
                assert_eq!(receipt["card_id"], id);
                assert_eq!(receipt["asset_sha256"], asset_pin);
                assert_eq!(receipt["execution_authorized"], false);
                assert_eq!(link["asset"]["origin"], "independently_authored");
                assert_eq!(
                    link["card_canonical_sha256"],
                    digest(&serde_json::to_vec(card).unwrap())
                );
                let roles: BTreeSet<_> = card["components"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|c| c["role"].as_str().unwrap())
                    .collect();
                let members = link["members"].as_array().unwrap();
                assert_eq!(
                    members.len(),
                    item["verification"]["objects"].as_u64().unwrap() as usize
                );
                for member in members {
                    assert!(roles.contains(member["card_component_role"].as_str().unwrap()));
                    assert!(member["selector"]["object_uuid"].as_str().is_some());
                }
                for view in ["axon", "section"] {
                    let preview = &item["previews"][view];
                    let image = std::fs::read(dir.join(preview["file"].as_str().unwrap())).unwrap();
                    assert!(image.starts_with(b"\x89PNG\r\n\x1a\n"));
                    assert_eq!(preview["sha256"], digest(&image));
                }
            }
        }
        assert_eq!(bound, cards.keys().cloned().collect());
    }
}
