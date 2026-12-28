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
