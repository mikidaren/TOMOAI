use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
fn hash(p: &Path) -> String {
    Sha256::digest(fs::read(p).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn tree(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, String>) {
    for item in fs::read_dir(dir).unwrap() {
        let p = item.unwrap().path();
        if p.is_dir() {
            tree(root, &p, out)
        } else {
            out.insert(p.strip_prefix(root).unwrap().to_owned(), hash(&p));
        }
    }
}
fn run(req: &Value) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_tomoai"))
        .args(["agent-professional-dwg", "batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(req).unwrap())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{:?}", out.status);
    serde_json::from_slice(&out.stdout).unwrap()
}
#[test]
#[ignore = "actual frozen native IFC writer and explicit generic occurrence mapping"]
fn actual_batch_explicit_native_ifc_export() {
    let root = PathBuf::from(std::env::var_os("TOMOAI_BATCH_IFC_OUT").unwrap());
    fs::create_dir(&root).unwrap();
    let native = PathBuf::from(std::env::var_os("TOMOAI_BATCH_IFC_NATIVE").unwrap());
    let native_sha = std::env::var("TOMOAI_BATCH_IFC_NATIVE_SHA").unwrap();
    let cp = PathBuf::from(std::env::var_os("TOMOAI_BATCH_IFC_CHECKPOINT").unwrap());
    let mapping = PathBuf::from(std::env::var_os("TOMOAI_BATCH_IFC_MAPPING").unwrap());
    let cp_sha = hash(&cp);
    let mapping_sha = hash(&mapping);
    assert_eq!(native_sha, hash(&native));
    let request = |leaf: &str| {
        json!({"schema":"tomoai.explicit-native-ifc-export-request/1","native":native,"native_sha256":native_sha,
        "checkpoint":cp,"checkpoint_sha256":cp_sha,"mapping":mapping,"mapping_sha256":mapping_sha,"out":root.join(leaf),"time_budget_seconds":120})
    };
    let mut wrong = request("wrong");
    wrong["mapping_sha256"] = json!("0".repeat(64));
    let batch = json!({"ledger_root":root.join("ledger"),"cases":[
        {"id":"first","action":"export-ifc","request":request("first")},
        {"id":"wrong-map","action":"export-ifc","request":wrong},
        {"id":"second","action":"export-ifc","request":request("second")}
    ]});
    let result = run(&batch);
    let rows = result["cases"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[1]["state"], "error");
    assert!(!root.join("wrong").exists());
    for row in [&rows[0], &rows[2]] {
        let status = &row["product_status"];
        assert_eq!(status["state"], "native_ifc_exported", "{row}");
        assert_eq!(status["native_occurrence_count"], 36);
        assert_eq!(status["source_occurrence_count"], 36);
        assert_eq!(status["ifc_export_performed"], true);
        assert_eq!(status["source_geometry_written"], false);
        assert_eq!(status["inputs_unchanged"], true);
        assert_eq!(status["independent_evaluation_performed"], false);
        let dir = root.join(row["case_id"].as_str().unwrap());
        assert_eq!(hash(&dir.join("model.ifc")), status["ifc_sha256"]);
        assert_eq!(
            hash(&dir.join("native-receipt.json")),
            status["native_receipt_sha256"]
        );
        let file = fs::read_to_string(dir.join("model.ifc")).unwrap();
        assert!(file.starts_with("ISO-10303-21;"));
        assert!(file.contains("IFCCOLUMN("));
    }
    assert_eq!(result["available_ifc_export_count"], 2);
    assert_eq!(result["new_ifc_export_count"], 2);
    let mut before = BTreeMap::new();
    tree(&root, &root, &mut before);
    let repeated = run(&batch);
    assert_eq!(repeated["available_ifc_export_count"], 2);
    assert_eq!(repeated["new_ifc_export_count"], 0);
    assert!(repeated["cases"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["reused"] == true));
    let mut after = BTreeMap::new();
    tree(&root, &root, &mut after);
    assert_eq!(before, after);
    assert_eq!(hash(&cp), cp_sha);
    assert_eq!(hash(&mapping), mapping_sha);
    fs::write(
        root.join("batch-proof.json"),
        serde_json::to_vec_pretty(&result).unwrap(),
    )
    .unwrap();
}
#[test]
#[ignore = "actual accepted generic source-bound component draft and native IFC writer"]
fn actual_batch_source_bound_map_export() {
    let root = PathBuf::from(std::env::var_os("TOMOAI_BATCH_MAP_IFC_OUT").unwrap());
    fs::create_dir(&root).unwrap();
    let native = PathBuf::from(std::env::var_os("TOMOAI_BATCH_IFC_NATIVE").unwrap());
    let native_sha = std::env::var("TOMOAI_BATCH_IFC_NATIVE_SHA").unwrap();
    let draft = PathBuf::from(std::env::var_os("TOMOAI_BATCH_MAP_IFC_DRAFT").unwrap());
    let cp = PathBuf::from(std::env::var_os("TOMOAI_BATCH_IFC_CHECKPOINT").unwrap());
    let cp_sha = hash(&cp);
    let draft_sha = hash(&draft);
    let request = |leaf: &str| {
        json!({"schema":"tomoai.cad2bim-map-export-ifc-request/1",
        "native":native,"native_sha256":native_sha,"checkpoint":cp,"checkpoint_sha256":cp_sha,
        "component_draft":draft,"component_draft_sha256":draft_sha,"out":root.join(leaf),
        "time_budget_seconds":120})
    };
    let mut wrong = request("wrong");
    wrong["component_draft_sha256"] = json!("0".repeat(64));
    let batch = json!({"ledger_root":root.join("ledger"),"cases":[
        {"id":"first","action":"map-export-ifc","request":request("first")},
        {"id":"wrong","action":"map-export-ifc","request":wrong},
        {"id":"second","action":"map-export-ifc","request":request("second")}
    ]});
    let result = run(&batch);
    let rows = result["cases"].as_array().unwrap();
    assert_eq!(rows[1]["state"], "error");
    assert!(!root.join("wrong").exists());
    for row in [&rows[0], &rows[2]] {
        let status = &row["product_status"];
        assert_eq!(status["state"], "native_ifc_exported", "{row}");
        assert_eq!(status["mapping_state"], "source_bound_mapping_prepared");
        assert_eq!(status["export"]["source_occurrence_count"], 6);
        assert_eq!(status["export"]["native_occurrence_count"], 6);
        assert_eq!(status["ifc_export_performed"], true);
        assert_eq!(status["component_draft_unchanged"], true);
        let dir = root.join(row["case_id"].as_str().unwrap());
        assert_eq!(hash(&dir.join("mapping.json")), status["mapping_sha256"]);
        assert_eq!(
            hash(&dir.join("source-binding.json")),
            status["source_binding_sha256"]
        );
        assert_eq!(
            hash(&dir.join("export/model.ifc")),
            status["export"]["ifc_sha256"]
        );
        let binding: Value =
            serde_json::from_slice(&fs::read(dir.join("source-binding.json")).unwrap()).unwrap();
        assert_eq!(binding["component_draft_sha256"], draft_sha);
        assert_eq!(binding["native_checkpoint_sha256"], cp_sha);
        assert_eq!(binding["components"].as_array().unwrap().len(), 6);
    }
    assert_eq!(result["available_ifc_export_count"], 2);
    assert_eq!(result["new_ifc_export_count"], 2);
    let mut before = BTreeMap::new();
    tree(&root, &root, &mut before);
    let repeated = run(&batch);
    assert_eq!(repeated["available_ifc_export_count"], 2);
    assert_eq!(repeated["new_ifc_export_count"], 0);
    let mut after = BTreeMap::new();
    tree(&root, &root, &mut after);
    assert_eq!(before, after);
    assert_eq!(hash(&draft), draft_sha);
    assert_eq!(hash(&cp), cp_sha);
    fs::write(
        root.join("batch-proof.json"),
        serde_json::to_vec_pretty(&result).unwrap(),
    )
    .unwrap();
}
#[test]
#[ignore = "actual generic two-source DXF through accepted native draft and automatic IFC export"]
fn actual_batch_dxf_to_ifc() {
    let root = PathBuf::from(std::env::var_os("TOMOAI_BATCH_DXF_IFC_OUT").unwrap());
    fs::create_dir(&root).unwrap();
    let source_native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
    let native = PathBuf::from(std::env::var_os("TOMOAI_BATCH_IFC_NATIVE").unwrap());
    let a = PathBuf::from(std::env::var_os("TOMOAI_BATCH_DXF_ARCH").unwrap());
    let b = PathBuf::from(std::env::var_os("TOMOAI_BATCH_DXF_STRUCT").unwrap());
    let a_sha = hash(&a);
    let b_sha = hash(&b);
    let req = json!({"schema":"tomoai.dxf-to-ifc-request/1","out":root.join("full"),
      "ifc_native":native,"ifc_native_sha256":hash(&native),"ifc_time_budget_seconds":120,
      "draft_request":{"schema":"tomoai.dxf-component-draft-request/1","native":source_native,"native_sha256":hash(&source_native),
        "sources":[{"id":"architectural","path":a,"sha256":a_sha,"role":"architectural","layer_selection":["GRID"],"owner_nominal_level_m":0.},
          {"id":"structural","path":b,"sha256":b_sha,"role":"structural","layer_selection":["GRID"],"owner_nominal_level_m":0.}],
        "vertical_rules":{"wall":{"base_offset_mm":0,"height_mm":3000},"column":{"base_offset_mm":0,"height_mm":2700},
          "beam":{"base_offset_mm":2700,"height_mm":300},"slab":{"base_offset_mm":-200,"height_mm":200},
          "foundation":{"base_offset_mm":-500,"height_mm":300},"roof":{"base_offset_mm":3000,"height_mm":200}},
        "allow_nominal_band_end_closure":true,"allow_isolated_draft":true}});
    let mut wrong = req.clone();
    wrong["out"] = json!(root.join("wrong"));
    wrong["ifc_native_sha256"] = json!("0".repeat(64));
    let batch = json!({"ledger_root":root.join("ledger"),"cases":[
      {"id":"wrong","action":"reconstruct-dxf","request":wrong},
      {"id":"full","action":"reconstruct-dxf","request":req}]});
    let result = run(&batch);
    let rows = result["cases"].as_array().unwrap();
    assert_eq!(rows[0]["state"], "error");
    assert!(!root.join("wrong").exists());
    let status = &rows[1]["product_status"];
    assert_eq!(status["state"], "native_ifc_exported", "{}", rows[1]);
    assert_eq!(status["draft_state"], "native_draft_ready");
    assert_eq!(status["accepted_component_count"], 6);
    assert_eq!(status["unresolved_candidate_count"], 5);
    assert_eq!(status["measurement_verified"], false);
    assert_eq!(status["physical_registration_verified"], false);
    assert_eq!(status["mapping_state"], "source_bound_mapping_prepared");
    assert_eq!(
        status["mapped_export"]["export"]["native_occurrence_count"],
        6
    );
    assert_eq!(status["provider_calls"], 0);
    assert_eq!(status["independent_evaluation_performed"], false);
    let out = root.join("full");
    assert_eq!(
        hash(&out.join("draft/component-draft.json")),
        status["draft_receipt_sha256"]
    );
    assert_eq!(
        hash(&out.join("draft/native/document/master.checkpoint.json")),
        status["native_checkpoint_sha256"]
    );
    assert_eq!(
        hash(&out.join("mapped-export/mapping.json")),
        status["mapped_export"]["mapping_sha256"]
    );
    assert_eq!(
        hash(&out.join("mapped-export/export/model.ifc")),
        status["mapped_export"]["export"]["ifc_sha256"]
    );
    let mut before = BTreeMap::new();
    tree(&root, &root, &mut before);
    let repeat = run(&batch);
    assert_eq!(repeat["available_ifc_export_count"], 1);
    assert_eq!(repeat["new_ifc_export_count"], 0);
    let mut after = BTreeMap::new();
    tree(&root, &root, &mut after);
    assert_eq!(before, after);
    assert_eq!(hash(&a), a_sha);
    assert_eq!(hash(&b), b_sha);
    fs::write(
        root.join("batch-proof.json"),
        serde_json::to_vec_pretty(&result).unwrap(),
    )
    .unwrap();
}
