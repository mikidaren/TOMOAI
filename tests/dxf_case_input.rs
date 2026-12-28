use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};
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
    assert!(result.status.success(), "{:?}", result.status);
    serde_json::from_slice(&result.stdout).unwrap()
}
fn write_case(root: &Path, name: &str, instruction: Option<&str>) {
    let case = root.join(name);
    fs::create_dir_all(case.join("input")).unwrap();
    for (file, unit) in [("architecture.dxf", 4), ("structure.dxf", 6)] {
        fs::write(case.join("input").join(file),format!("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n{unit}\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nENDSEC\n0\nEOF\n")).unwrap();
    }
    if let Some(text) = instruction {
        fs::write(case.join("instruction.md"), text).unwrap();
    }
}
#[test]
fn actual_case_discovery_and_owner_hints() {
    let root = std::env::temp_dir().join(format!(
        "tomoai-case-discovery-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let input = root.join("cases");
    fs::create_dir_all(&input).unwrap();
    let zh="图纸单位为毫米。\n这个交点在建筑 DXF 中的坐标为 (-1234.5, 8920) 毫米。正 X 由 2 轴指向 5 轴，两轴间距 6000 毫米。正 Y 由 C 轴指向 E 轴。C 至 E 轴间距 8 米。\n首层、二层、四层完成面标高依次为 0、3.3、9.7 米。\n屋脊为 12 米。";
    let en="Drawing units: cm. Architectural DXF origin: (75, 150) cm. Positive X from axis G to axis H, spacing 4 m. Positive Y from axis 4 to axis 7.\nGround finished floor elevation: -0.25 m. Structural slab height unknown.";
    write_case(&input, "a", Some(zh));
    write_case(&input, "b", None);
    write_case(&input, "c", Some(en));
    let result = run(&json!({"case_directory":input,"out":root.join("out")}));
    let rows = result["cases"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[1]["state"], "error");
    let a = &rows[0]["product_status"];
    assert_eq!(a["state"], "case_inputs_prepared");
    assert_eq!(a["sources"].as_array().unwrap().len(), 2);
    assert_eq!(a["owner_hints"]["instruction_unit_assumption"], "mm");
    assert_eq!(
        a["owner_hints"]["sheet_anchor_hints"]["source_origin_xy_m"],
        json!([-1.2345, 8.92])
    );
    assert_eq!(
        a["owner_hints"]["sheet_anchor_hints"]["x_axis_labels"],
        json!(["2", "5"])
    );
    assert_eq!(a["owner_hints"]["sheet_anchor_hints"]["x_axis_span_m"], 6.);
    assert_eq!(a["owner_hints"]["sheet_anchor_hints"]["y_axis_span_m"], 8.);
    assert_eq!(
        a["owner_hints"]["finished_level_elevations"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(a["owner_hints"]["vertical_rules_inferred"], false);
    let b = &rows[2]["product_status"];
    assert_eq!(b["owner_hints"]["instruction_unit_assumption"], "cm");
    assert_eq!(
        b["owner_hints"]["sheet_anchor_hints"]["source_origin_xy_m"],
        json!([0.75, 1.5])
    );
    assert_eq!(
        b["owner_hints"]["sheet_anchor_hints"]["y_axis_labels"],
        json!(["4", "7"])
    );
    assert!(b["owner_hints"]["sheet_anchor_hints"]["y_axis_span_m"].is_null());
    assert_eq!(
        b["owner_hints"]["finished_level_elevations"][0]["elevation_m"],
        -0.25
    );
    for row in [a, b] {
        assert_eq!(row["native_model_generated"], false);
        assert_eq!(row["provider_calls"], 0);
    }
    assert_eq!(
        fs::read_to_string(root.join("out/case-001/instruction.md")).unwrap(),
        zh
    );
    assert_eq!(
        fs::read_to_string(root.join("out/case-003/instruction.md")).unwrap(),
        en
    );
    let repeat = run(&json!({"case_directory":input,"out":root.join("out")}));
    assert!(repeat["cases"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["reused"] == true));
    println!("actual generic case discovery root {}", root.display());
}
