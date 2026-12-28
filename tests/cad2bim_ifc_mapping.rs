//! Real source-bound component draft -> deterministic IFC manifest -> native
//! exact exporter. Operator supplies an actual generic source/native fixture;
//! no reference answer, model call, geometry recipe, or fake native response.
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "needs actual accepted DXF component draft and pinned TOMO3D executable"]
fn actual_accepted_component_draft_exports_native_ifc() {
    use serde_json::Value;
    use sha2::{Digest, Sha256};
    use std::{env, fs, path::PathBuf, process::Command};
    use tomoai_core::cad2bim_ifc_mapping::prepare_cad2bim_ifc_mapping;
    let path = |k: &str| PathBuf::from(env::var_os(k).expect(k));
    let draft = path("TOMO_CAD2BIM_COMPONENT_DRAFT");
    let cp = path("TOMO_CAD2BIM_NATIVE_CP");
    let cli = path("TOMO_CAD2BIM_NATIVE_CLI");
    let out = path("TOMO_CAD2BIM_MAPPING_PROOF");
    let hash = |p: &PathBuf| {
        Sha256::digest(fs::read(p).unwrap())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    };
    assert_eq!(hash(&cli), env::var("TOMO_CAD2BIM_NATIVE_PIN").unwrap());
    let before = hash(&cp);
    let prepared =
        prepare_cad2bim_ifc_mapping(&draft, &cp).expect("actual accepted source/native binding");
    let repeated = prepare_cad2bim_ifc_mapping(&draft, &cp).unwrap();
    assert_eq!(prepared.manifest, repeated.manifest);
    assert!(!out.exists());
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
    let n = prepared.manifest["mapping"]["occurrences"]
        .as_array()
        .unwrap()
        .len();
    assert!(n > 0);
    let output = Command::new(&cli)
        .args(["ifc", "export-model"])
        .arg(&cp)
        .arg("--mapping")
        .arg(out.join("mapping.json"))
        .arg("--out")
        .arg(out.join("model.ifc"))
        .output()
        .unwrap();
    fs::write(out.join("native-export.stderr.txt"), &output.stderr).unwrap();
    fs::write(out.join("native-export.receipt.json"), &output.stdout).unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let receipt: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(receipt["complete_scene_export"], true);
    assert_eq!(receipt["occurrences"].as_array().unwrap().len(), n);
    assert_eq!(
        receipt["source_occurrences"],
        prepared.manifest["source_occurrences"]
    );
    assert_eq!(hash(&cp), before);
    assert_eq!(
        receipt["bytes"].as_u64(),
        Some(fs::metadata(out.join("model.ifc")).unwrap().len())
    );
    eprintln!("actual native IFC products={n}, source pin {before}");
}
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "needs actual accepted source component draft and pinned factorized native CLI"]
fn actual_accepted_logical_components_export_factorized_ifc() {
    use serde_json::Value;
    use sha2::{Digest, Sha256};
    use std::{env, fs, path::PathBuf, process::Command};
    use tomoai_core::cad2bim_ifc_mapping::prepare_cad2bim_ifc_factorized_mapping;
    let path = |k: &str| PathBuf::from(env::var_os(k).expect(k));
    let draft = path("TOMO_CAD2BIM_COMPONENT_DRAFT");
    let cp = path("TOMO_CAD2BIM_NATIVE_CP");
    let exe = path("TOMO_CAD2BIM_NATIVE_CLI");
    let out = path("TOMO_CAD2BIM_MAPPING_PROOF");
    let hash = |p: &PathBuf| {
        Sha256::digest(fs::read(p).unwrap())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    };
    assert_eq!(hash(&exe), env::var("TOMO_CAD2BIM_NATIVE_PIN").unwrap());
    let cp_before = hash(&cp);
    let draft_before = hash(&draft);
    let prepared = prepare_cad2bim_ifc_factorized_mapping(&draft, &cp).unwrap();
    let repeated = prepare_cad2bim_ifc_factorized_mapping(&draft, &cp).unwrap();
    assert_eq!(prepared.manifest, repeated.manifest);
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
    let run = Command::new(&exe)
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
    let receipt: Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(receipt["complete_scene_export"], true);
    assert_eq!(receipt["native_part_local_geometry_cold_verified"], true);
    assert_eq!(
        receipt["logical_product_count"].as_u64().unwrap() as usize,
        prepared.manifest["logical_products"]
            .as_array()
            .unwrap()
            .len()
    );
    assert_eq!(
        receipt["native_part_count"].as_u64().unwrap() as usize,
        prepared.manifest["source_occurrences"]
            .as_array()
            .unwrap()
            .len()
    );
    assert_eq!(
        receipt["source_occurrences"],
        prepared.manifest["source_occurrences"]
    );
    assert_eq!(
        receipt["logical_products"],
        prepared.source_binding["logical_products"]
    );
    let parts = prepared.source_binding["components"].as_array().unwrap();
    for logical in receipt["logical_products"].as_array().unwrap() {
        for id in logical["body_ids"].as_array().unwrap() {
            let binding = parts.iter().find(|b| b["ifc_body_id"] == *id).unwrap();
            assert_eq!(binding["ifc_uuid"], logical["uuid"]);
            assert_eq!(
                binding["binding_kind"],
                "native_part_of_logical_ifc_product"
            );
        }
    }
    // The exact same real native document and logical mapping export again
    // without changing any source or semantic GUID.
    let again = Command::new(&exe)
        .args(["ifc", "export-model"])
        .arg(&cp)
        .arg("--mapping")
        .arg(out.join("mapping.json"))
        .arg("--out")
        .arg(out.join("repeat.ifc"))
        .output()
        .unwrap();
    assert!(
        again.status.success(),
        "{}",
        String::from_utf8_lossy(&again.stderr)
    );
    assert_eq!(
        fs::read(out.join("model.ifc")).unwrap(),
        fs::read(out.join("repeat.ifc")).unwrap()
    );
    assert_eq!(hash(&cp), cp_before);
    assert_eq!(hash(&draft), draft_before);
    eprintln!(
        "actual factorized IFC logical products={} native parts={}",
        receipt["logical_product_count"], receipt["native_part_count"]
    );
}
