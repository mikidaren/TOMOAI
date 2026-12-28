use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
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
fn run(value: &Value) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_tomoai"))
        .args(["agent-professional-dwg", "prepare-cases"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(value).unwrap())
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stdout)
    );
    serde_json::from_slice(&result.stdout).unwrap()
}
#[test]
#[ignore = "actual native prepared source carrier and generic pair"]
fn actual_case_sources_from_owner_instruction() {
    let root = PathBuf::from(std::env::var_os("TOMOAI_CASE_PIPELINE_OUT").unwrap());
    fs::create_dir(&root).unwrap();
    let case_parent = root.join("cases");
    let case = case_parent.join("case");
    fs::create_dir_all(case.join("input")).unwrap();
    let fixture = PathBuf::from(std::env::var_os("TOMOAI_CASE_PIPELINE_FIXTURE").unwrap());
    for filename in ["architecture.dxf", "structure.dxf"] {
        fs::copy(fixture.join(filename), case.join("input").join(filename)).unwrap();
    }
    fs::write(case.join("instruction.md"),"Drawing units: mm. Architectural DXF origin: (0, 0) mm. Positive X from axis 1 to axis 3, spacing 7 m. Positive Y from axis A to axis C, spacing 10 m.\nGround finished floor elevation: 0 m.").unwrap();
    let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
    let req = json!({"native":native,"native_sha256":hash(&native),"axis_match_tolerance_mm":1});
    let result =
        run(&json!({"case_directory":case_parent,"out":root.join("first"),"source_pipeline":req}));
    let r = &result["cases"][0]["product_status"];
    assert_eq!(r["state"], "full_case_sources_ready", "{result}");
    assert_eq!(r["registration_state"], "nominal_candidates_ready");
    assert_eq!(r["source_results"].as_array().unwrap().len(), 2);
    assert_eq!(r["unique_nominal_mapping_count"], 3);
    assert_eq!(r["native_geometry_written"], false);
    let mut caches = serde_json::Map::new();
    for source in r["source_results"].as_array().unwrap() {
        assert_eq!(source["state"], "full_source_inventory_ready");
        assert_eq!(source["cache_reused"], false);
        assert_eq!(
            source["spatial_roi_fallback"]["state"], "not_needed",
            "{source}"
        );
        caches.insert(
            source["source_sha256"].as_str().unwrap().into(),
            source["prepared_pages"].clone(),
        );
    }
    let mut next = req.clone();

    next["prepared_sources"] = Value::Object(caches);
    let reused = run(
        &json!({"case_directory":case_parent,"out":root.join("cache_reuse"),"source_pipeline":next}),
    );
    let rs = &reused["cases"][0]["product_status"];
    assert_eq!(rs["state"], "full_case_sources_ready", "{reused}");
    assert_eq!(rs["unique_nominal_mapping_count"], 3);
    assert!(rs["source_results"]
        .as_array()
        .unwrap()
        .iter()
        .all(|s| s["cache_reused"] == true));
    fs::write(
        root.join("proof.json"),
        serde_json::to_vec_pretty(&json!({"fresh":result,"reused_cache":reused})).unwrap(),
    )
    .unwrap();
}
