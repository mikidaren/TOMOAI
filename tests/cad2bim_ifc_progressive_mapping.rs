#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "actual ordered source stages and verified native append receipt chain"]
fn actual_progressive_native_source_stages_export_one_complete_ifc() {
    use serde_json::Value;
    use sha2::{Digest, Sha256};
    use std::{env, fs, path::PathBuf, process::Command};
    use tomoai_core::cad2bim_ifc_mapping::prepare_cad2bim_ifc_factorized_mapping;
    use tomoai_core::cad2bim_ifc_progressive_mapping::prepare_cad2bim_ifc_progressive_mapping;
    let path = |k: &str| PathBuf::from(env::var_os(k).expect(k));
    let receipt = path("TOMO_PROGRESSIVE_DRAFT_RECEIPT");
    let cp = path("TOMO_PROGRESSIVE_NATIVE_CP");
    let out = path("TOMO_PROGRESSIVE_IFC_PROOF");
    let native = path("TOMO_CAD2BIM_NATIVE_CLI");
    let pin = env::var("TOMO_CAD2BIM_NATIVE_PIN").unwrap();
    let hash = |p: &PathBuf| Sha256::digest(fs::read(p).unwrap());
    let before = hash(&cp);
    let receipt_before = hash(&receipt);
    let d: Value = serde_json::from_slice(&fs::read(&receipt).unwrap()).unwrap();
    let stages = d["stages"].as_array().unwrap();
    assert!(stages.len() >= 2);
    let prepared = prepare_cad2bim_ifc_progressive_mapping(&receipt, &cp).unwrap();
    let mut expected = 0;
    let mut native_parts = 0;
    for stage in stages {
        let relative = |k: &str| {
            let p = PathBuf::from(stage[k].as_str().unwrap());
            if p.is_absolute() {
                p
            } else {
                receipt.parent().unwrap().join(p)
            }
        };
        let original = prepare_cad2bim_ifc_factorized_mapping(
            &relative("component_draft_path"),
            &relative("checkpoint_path"),
        )
        .unwrap();
        let logical = original.manifest["logical_products"].as_array().unwrap();

        for product in logical {
            let parts = product["body_ids"].as_array().unwrap();
            let retired = d["retired_components"].as_array().is_some_and(|rows| {
                rows.iter().any(|r| {
                    r["stage_id"] == stage["stage_id"]
                        && original.source_binding["components"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|p| {
                                p["component_id"] == r["component_id"]
                                    && parts.contains(&p["ifc_body_id"])
                            })
                })
            });
            let retained = prepared.manifest["logical_products"]
                .as_array()
                .unwrap()
                .contains(product);
            if retired {
                assert!(
                    !retained,
                    "explicit native retired product must not be exported"
                );
                continue;
            }
            expected += 1;
            native_parts += parts.len();
            assert!(
                retained,
                "original stage logical GUID and body bindings must remain exact"
            );
        }
    }
    let native_hash = hash(&native)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    assert_eq!(native_hash, pin);
    fs::create_dir(&out).unwrap();
    fs::write(
        out.join("mapping.json"),
        serde_json::to_vec_pretty(&prepared.manifest).unwrap(),
    )
    .unwrap();
    fs::write(
        out.join("source-binding.json"),
        serde_json::to_vec_pretty(&prepared.source_binding).unwrap(),
    )
    .unwrap();
    let run = Command::new(&native)
        .args(["ifc", "export-model"])
        .arg(&cp)
        .arg("--mapping")
        .arg(out.join("mapping.json"))
        .arg("--out")
        .arg(out.join("model.ifc"))
        .output()
        .unwrap();
    fs::write(out.join("native-export.stderr.txt"), &run.stderr).unwrap();
    fs::write(out.join("native-export.receipt.json"), &run.stdout).unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let actual: Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(actual["complete_scene_export"], true);
    assert_eq!(actual["native_part_local_geometry_cold_verified"], true);
    assert_eq!(
        actual["source_occurrences"],
        prepared.manifest["source_occurrences"]
    );
    assert_eq!(
        actual["logical_products"],
        prepared.manifest["logical_products"]
    );
    assert_eq!(
        actual["logical_product_count"].as_u64(),
        Some(expected as u64)
    );
    assert_eq!(
        actual["native_part_count"].as_u64(),
        Some(native_parts as u64)
    );
    assert_eq!(
        hash(&native)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        pin
    );
    assert_eq!(hash(&cp), before);
    assert_eq!(hash(&receipt), receipt_before);
    assert!(out.join("model.ifc").is_file());
    eprintln!(
        "actual progressive stage count={} logical products={expected} native parts={native_parts}",
        stages.len()
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "actual ordered source stages and verified native append receipt chain"]
fn actual_progressive_source_stages_export_verified_opening_ifc() {
    use serde_json::Value;
    use sha2::{Digest, Sha256};
    use std::{env, fs, path::PathBuf};
    use tomoai_core::cad2bim_ifc_mapping::prepare_cad2bim_ifc_factorized_mapping;
    use tomoai_core::cad2bim_ifc_progressive_mapping::{
        export_cad2bim_ifc_progressive, prepare_cad2bim_ifc_progressive_mapping,
    };
    let path = |k: &str| PathBuf::from(env::var_os(k).expect(k));
    let receipt = path("TOMO_PROGRESSIVE_DRAFT_RECEIPT");
    let cp = path("TOMO_PROGRESSIVE_NATIVE_CP");
    let out = path("TOMO_PROGRESSIVE_IFC_PROOF");
    let native = path("TOMO_CAD2BIM_NATIVE_CLI");
    let pin = env::var("TOMO_CAD2BIM_NATIVE_PIN").unwrap();
    let hash = |p: &PathBuf| Sha256::digest(fs::read(p).unwrap());
    let before = hash(&cp);
    let receipt_before = hash(&receipt);
    let d: Value = serde_json::from_slice(&fs::read(&receipt).unwrap()).unwrap();
    let stages = d["stages"].as_array().unwrap();
    assert!(stages.len() >= 2);
    let prepared = prepare_cad2bim_ifc_progressive_mapping(&receipt, &cp).unwrap();
    let mut expected = 0;
    let mut native_parts = 0;
    for stage in stages {
        let relative = |k: &str| {
            let p = PathBuf::from(stage[k].as_str().unwrap());
            if p.is_absolute() {
                p
            } else {
                receipt.parent().unwrap().join(p)
            }
        };
        let original = prepare_cad2bim_ifc_factorized_mapping(
            &relative("component_draft_path"),
            &relative("checkpoint_path"),
        )
        .unwrap();
        let logical = original.manifest["logical_products"].as_array().unwrap();

        for product in logical {
            let parts = product["body_ids"].as_array().unwrap();
            let retired = d["retired_components"].as_array().is_some_and(|rows| {
                rows.iter().any(|r| {
                    r["stage_id"] == stage["stage_id"]
                        && original.source_binding["components"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|p| {
                                p["component_id"] == r["component_id"]
                                    && parts.contains(&p["ifc_body_id"])
                            })
                })
            });
            let retained = prepared.manifest["logical_products"]
                .as_array()
                .unwrap()
                .contains(product);
            if retired {
                assert!(
                    !retained,
                    "explicit native retired product must not be exported"
                );
                continue;
            }
            expected += 1;
            native_parts += parts.len();
            assert!(
                retained,
                "original stage logical GUID and body bindings must remain exact"
            );
        }
    }
    let got = export_cad2bim_ifc_progressive(&receipt, &cp, &native, &pin, &out).unwrap();
    assert_eq!(
        got.result["native_receipt"]["logical_product_count"].as_u64(),
        Some(expected as u64)
    );
    assert_eq!(
        got.result["native_receipt"]["native_part_count"].as_u64(),
        Some(native_parts as u64)
    );
    assert_eq!(got.result["source_unchanged"], true);
    let expected_links = env::var("TOMO_PROGRESSIVE_EXPECTED_LINKS")
        .expect("expected actual source-bound opening count")
        .parse::<u64>()
        .unwrap();
    assert_eq!(got.result["linked_openings"].as_u64(), Some(expected_links));
    assert_eq!(hash(&cp), before);
    assert_eq!(hash(&receipt), receipt_before);
    assert!(got.ifc.is_file());
    eprintln!(
        "actual progressive stage count={} logical products={expected} native parts={native_parts}",
        stages.len()
    );
}
