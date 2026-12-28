use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};
fn hash(p: &Path) -> String {
    Sha256::digest(fs::read(p).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn source() -> Vec<u8> {
    let mut d=String::from("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n1\n0\nLAYER\n2\nLEVEL\n70\n0\n62\n7\n6\nCONTINUOUS\n0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    d.push_str("0\nLINE\n5\n50\n8\nLEVEL\n10\n0\n20\n0\n30\n0\n11\n5000\n21\n0\n31\n0\n");
    for (i, (text, x, y)) in [
        ("Structural level schedule", 1000, -1500),
        ("Main storey number", 0, 0),
        ("Elevation (m)", 2000, 0),
        ("Structural datum", 2000, 400),
        ("Storey height (m)", 4000, 0),
        ("-0.20", 1500, 1000),
        ("1", 0, 1500),
        ("2700", 3500, 1500),
        ("2.50", 1500, 2000),
        ("2", 0, 2500),
        ("2.8", 3500, 2500),
        ("5.30", 1500, 3000),
    ]
    .iter()
    .enumerate()
    {
        d.push_str(&format!(
            "0\nTEXT\n5\n{:X}\n8\nLEVEL\n10\n{x}\n20\n{y}\n30\n0\n40\n100\n1\n{text}\n",
            100 + i
        ));
    }
    d.push_str("0\nENDSEC\n0\nEOF\n");
    d.into_bytes()
}
#[test]
#[ignore = "actual native source locator with split headers and ordinal interval rows"]
fn actual_structural_interval_source_table() {
    let root = PathBuf::from(std::env::var_os("TOMOAI_DXF_INTERVAL_OUT").unwrap());
    fs::create_dir(&root).unwrap();
    let drawing = root.join("scope.dxf");
    let bytes = source();
    fs::write(&drawing, &bytes).unwrap();
    let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
    let pin = hash(&native);
    let sha = hash(&drawing);
    let prepared = tomoai_core::dxf_prepared_pages::prepare_local_dxf_source_pages(
        &drawing,
        &sha,
        &native,
        &pin,
        Some("mm"),
        &root.join("pages"),
    )
    .unwrap();
    let inv_dir = root.join("inventory");
    let req = json!({"schema":"tomoai.dxf-semantic-inventory-request/1","native":native,"native_sha256":pin,"source_id":"structural","drawing":drawing,"source_sha256":sha,"out":inv_dir,"unit_assumption":"mm","prepared_pages":prepared["prepared"],"build_topology":false,"retain_all_actual_segments":false});
    let inv = tomoai_core::dxf_semantic_inventory::run_inventory_request(
        &serde_json::to_vec(&req).unwrap(),
    )
    .unwrap();
    assert_eq!(inv["all_native_pages_read"], true);
    let inventory = inv_dir.join("semantic-inventory.json");
    let request = json!({"schema":"tomoai.dxf-source-level-table-request/1","native":native,"native_sha256":pin,"out":root.join("levels"),
   "source":{"source_id":"structural","drawing":drawing,"source_sha256":sha,"inventory":inventory,"inventory_sha256":hash(&inventory),"unit_assumption":"mm"}});
    let table = tomoai_core::dxf_level_tables::run_level_table_request(
        &serde_json::to_vec(&request).unwrap(),
    )
    .unwrap();
    let rows = table["consensus_interval_rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "{table}");
    assert_eq!(rows[0]["interval_key"], "floor_1");
    assert_eq!(rows[0]["lower_elevation_m"], -0.2);
    assert_eq!(rows[0]["upper_elevation_m"], 2.5);
    assert_eq!(
        rows[0]["actual_source_interval_rows"][0]["height_column_evidence"]["state"],
        "declared_height_conflicts_with_adjacent_datums"
    );
    assert_eq!(
        rows[0]["actual_source_interval_rows"][0]["height_column_evidence"]
            ["automatic_unit_reinterpretation"],
        false
    );
    let second = &rows[1]["actual_source_interval_rows"][0];
    assert_eq!(
        second["height_column_evidence"]["state"],
        "agrees_with_adjacent_datums"
    );
    assert_eq!(rows[1]["upper_elevation_m"], 5.3);
    assert_eq!(table["consensus_level_rows"].as_array().unwrap().len(), 4);
    assert_eq!(fs::read(drawing).unwrap(), bytes);
}
