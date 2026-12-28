#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "actual authored native family and pinned IFC logical-opening carrier"]
fn actual_native_door_family_automatically_exports_opening_relations() {
    use sha2::{Digest, Sha256};
    use std::{env, fs, path::PathBuf};
    use tomoai_core::cad2bim_ifc_opening_exchange::export_native_door_family_ifc;
    let path = |k: &str| PathBuf::from(env::var_os(k).expect(k));
    let source = path("TOMO_DOOR_FAMILY_RECEIPT");
    let cp = path("TOMO_DOOR_FAMILY_CP");
    let native = path("TOMO_CAD2BIM_NATIVE_CLI");
    let pin = env::var("TOMO_CAD2BIM_NATIVE_PIN").unwrap();
    let out = path("TOMO_DOOR_OPENING_PROOF");
    let hash = |p: &PathBuf| Sha256::digest(fs::read(p).unwrap());
    let original = hash(&cp);
    let original_receipt = hash(&source);
    let got = export_native_door_family_ifc(&source, &cp, 0, &native, &pin, &out).unwrap();
    assert_eq!(got.result["actual_ifc_exported"], true);
    let d: serde_json::Value = serde_json::from_slice(&fs::read(&source).unwrap()).unwrap();
    let pairs = d["single_leaf_door_family_proof"]["native_relations"]
        .as_array()
        .unwrap()
        .len() as u64;
    assert_eq!(got.result["linked_openings"], pairs);
    assert_eq!(got.result["unlinked_openings"], 0);
    assert_eq!(got.result["native_receipt"]["opening_cutter_count"], pairs);
    assert_eq!(
        got.result["native_receipt"]["logical_product_count"],
        pairs * 2
    );
    assert_eq!(got.result["native_receipt"]["native_part_count"], pairs * 7);
    assert_eq!(got.result["source_unchanged"], true);
    assert_ne!(got.exchange_checkpoint, cp);
    assert!(got.ifc.is_file());
    assert_eq!(hash(&cp), original);
    assert_eq!(hash(&source), original_receipt);
    eprintln!("actual auto native door IFC linked pair count={pairs}");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "actual accepted material draft, no source evidence for added missing relation"]
fn unlinked_opening_keeps_real_material_ifc_export() {
    use serde_json::{json, Value};
    use sha2::{Digest, Sha256};
    use std::{env, fs, path::PathBuf};
    use tomoai_core::cad2bim_ifc_opening_exchange::export_accepted_cad2bim_ifc_openings;
    let path = |k: &str| PathBuf::from(env::var_os(k).expect(k));
    let source = path("TOMO_CAD2BIM_COMPONENT_DRAFT");
    let cp = path("TOMO_CAD2BIM_NATIVE_CP");
    let native = path("TOMO_CAD2BIM_NATIVE_CLI");
    let pin = env::var("TOMO_CAD2BIM_NATIVE_PIN").unwrap();
    let root = path("TOMO_UNLINKED_OPENING_PROOF");
    fs::create_dir(&root).unwrap();
    let original = Sha256::digest(fs::read(&source).unwrap());
    let original_cp = Sha256::digest(fs::read(&cp).unwrap());
    let mut d: Value = serde_json::from_slice(&fs::read(&source).unwrap()).unwrap();
    let collection = PathBuf::from(d["source_collection"].as_str().unwrap());
    let target = root.join(&collection);
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::copy(source.parent().unwrap().join(&collection), target).unwrap();
    // Not a fabricated source-bound relationship. This intentionally has no
    // evidence/host and must not prevent the real existing material export.
    d["accepted_opening_bindings"] = json!([{"opening_id":"unlinked-candidate","native_host_binding_verified":false,"source_references":[]}]);
    let review = root.join("draft-with-unlinked-candidate.json");
    fs::write(&review, serde_json::to_vec_pretty(&d).unwrap()).unwrap();
    let got =
        export_accepted_cad2bim_ifc_openings(&review, &cp, &native, &pin, &root.join("export"))
            .unwrap();
    assert_eq!(got.result["linked_openings"], 0);
    assert_eq!(got.result["unlinked_openings"], 1);
    assert_eq!(
        got.result["native_receipt"]["logical_product_count"]
            .as_u64()
            .unwrap() as usize,
        d["accepted_component_candidates"].as_array().unwrap().len()
    );
    assert_eq!(got.result["native_receipt"]["opening_cutter_count"], 0);
    assert_eq!(got.exchange_checkpoint, fs::canonicalize(&cp).unwrap());
    assert_eq!(Sha256::digest(fs::read(&source).unwrap()), original);
    assert_eq!(Sha256::digest(fs::read(&cp).unwrap()), original_cp);
    eprintln!("unlinked relation retained; material IFC produced");
}
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "real accepted CAD component draft with native fills but no bound host relation"]
fn actual_native_fillings_without_host_still_export_as_unlinked_products() {
    use serde_json::Value;
    use std::{collections::BTreeSet, env, fs, path::PathBuf};
    use tomoai_core::cad2bim_ifc_opening_exchange::export_accepted_cad2bim_ifc_openings;
    let path = |k: &str| PathBuf::from(env::var_os(k).expect(k));
    let draft = path("TOMO_UNLINKED_FILLING_DRAFT");
    let cp = path("TOMO_UNLINKED_FILLING_CP");
    let native = path("TOMO_CAD2BIM_NATIVE_CLI");
    let out = path("TOMO_UNLINKED_FILLING_PROOF");
    let pin = env::var("TOMO_CAD2BIM_NATIVE_PIN").unwrap();
    let d: Value = serde_json::from_slice(&fs::read(&draft).unwrap()).unwrap();
    assert!(d["accepted_opening_bindings"]
        .as_array()
        .is_none_or(Vec::is_empty));
    let fills = d["accepted_component_candidates"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| matches!(c["class"].as_str(), Some("door" | "window")))
        .map(|c| c["component_id"].as_str().unwrap())
        .collect::<BTreeSet<_>>();
    assert!(!fills.is_empty());
    let result = export_accepted_cad2bim_ifc_openings(&draft, &cp, &native, &pin, &out).unwrap();
    assert_eq!(result.result["linked_openings"], 0);
    assert_eq!(
        result.result["unlinked_filling_components"].as_u64(),
        Some(fills.len() as u64)
    );
    assert_eq!(result.result["native_receipt"]["opening_cutter_count"], 0);
    assert_eq!(
        result.result["native_receipt"]["logical_product_count"]
            .as_u64()
            .unwrap() as usize,
        d["accepted_component_candidates"].as_array().unwrap().len()
    );
    let b: Value =
        serde_json::from_slice(&fs::read(out.join("source-binding.json")).unwrap()).unwrap();
    assert_eq!(b["opening_relationship_state"], "partial_or_unlinked");
    assert_eq!(
        b["unlinked_filling_components"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["filling_component_id"].as_str().unwrap())
            .collect::<BTreeSet<_>>(),
        fills
    );
    eprintln!("actual unlinked filling products={}", fills.len());
}
