use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
fn hash(path: &Path) -> String {
    Sha256::digest(fs::read(path).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn tree(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, String>) {
    for item in fs::read_dir(dir).unwrap() {
        let path = item.unwrap().path();
        if path.is_dir() {
            tree(root, &path, out);
        } else {
            out.insert(path.strip_prefix(root).unwrap().to_owned(), hash(&path));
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
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success(), "{:?}", result.status);
    serde_json::from_slice(&result.stdout).unwrap()
}
#[test]
#[ignore = "actual generic multi-file native DXF collection through product batch, no provider"]
fn actual_batch_multi_dxf_source_collection() {
    let root = PathBuf::from(std::env::var_os("TOMOAI_BATCH_DXF_OUT").unwrap());
    fs::create_dir(&root).unwrap();
    let source_root = PathBuf::from(std::env::var_os("TOMOAI_BATCH_DXF_FIXTURE").unwrap());
    let native = PathBuf::from(std::env::var_os("TOMOAI_FLOOR_TEST_NATIVE").unwrap());
    let native_sha = std::env::var("TOMOAI_FLOOR_TEST_NATIVE_SHA").unwrap();
    let sources = [
        source_root.join("architectural-grid-mm.dxf"),
        source_root.join("structural-grid-m.dxf"),
        source_root.join("unresolved-grid.dxf"),
    ];
    let pins = sources.iter().map(|p| hash(p)).collect::<Vec<_>>();
    let files = [
        json!({"id":"architecture","path":sources[0],"sha256":pins[0],"layer_selection":["A-GRID"],"role":"architectural"}),
        json!({"id":"structure","path":sources[1],"sha256":pins[1],"layer_selection":["S-AXIS"],"role":"structural"}),
        json!({"id":"unresolved","path":sources[2],"sha256":pins[2],"layer_selection":["U-GRID"],"role":"unconfirmed"}),
    ];
    let case = |leaf: &str, rows: &[Value]| json!({"schema":"tomoai.dxf-reference-collection-request/1","native":native,"native_sha256":native_sha,"out":root.join(leaf),"sources":rows});
    let mut bad = case("bad", &files[..2]);
    bad["sources"][0]["sha256"] = json!("0".repeat(64));
    let req = json!({"ledger_root":root.join("ledger"),"cases":[
        {"id":"paired","action":"prepare-dxf","request":case("paired",&files[..2])},
        {"id":"wrong-pin","action":"prepare-dxf","request":bad},
        {"id":"partial","action":"prepare-dxf","request":case("partial",&files)}
    ]});
    let result = run(&req);
    let rows = result["cases"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[1]["state"], "error");
    assert!(!root.join("bad").exists());
    assert_eq!(
        rows[0]["product_state"], "source_collection_prepared",
        "{}",
        rows[0]
    );
    assert_eq!(
        rows[2]["product_state"], "source_collection_partial",
        "{}",
        rows[2]
    );
    for row in [&rows[0], &rows[2]] {
        let status = &row["product_status"];
        assert_eq!(status["source_stage_only"], true);
        assert_eq!(status["native_model_generated"], false);
        assert_eq!(status["geometry_written"], false);
        assert_eq!(status["provider_calls"], 0);
        assert_eq!(status["physical_registration_verified"], false);
        assert_eq!(status["automatic_nominal_mapping_count"], 1);
        let read = &status["sources"].as_array().unwrap();
        assert_eq!(read[0]["resolved_units"], "Millimeters");
        assert_eq!(read[1]["resolved_units"], "Meters");
    }
    let mut before = BTreeMap::new();
    tree(&root, &root, &mut before);
    let re = run(&req);
    assert!(re["cases"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["reused"] == true));
    let mut after = BTreeMap::new();
    tree(&root, &root, &mut after);
    assert_eq!(before, after);
    assert_eq!(pins, sources.iter().map(|p| hash(p)).collect::<Vec<_>>());
    fs::write(
        root.join("batch-proof.json"),
        serde_json::to_vec_pretty(&result).unwrap(),
    )
    .unwrap();
}
