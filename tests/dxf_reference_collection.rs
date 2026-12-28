//! Actual native cross-file DXF registration with a transparent synthetic grid.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf};
fn hash(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn grid(unit: u32, layer: &str, point: impl Fn([f64; 2]) -> [f64; 2]) -> Vec<u8> {
    let mut raw=format!("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n{unit}\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n1\n0\nLAYER\n2\n{layer}\n70\n0\n62\n7\n6\nCONTINUOUS\n0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    let lines = [0., 3., 7.]
        .into_iter()
        .map(|x| ([x, -1.], [x, 11.]))
        .chain([0., 4., 10.].into_iter().map(|y| ([-1., y], [8., y])));
    for (i, (a, b)) in lines.enumerate() {
        let a = point(a);
        let b = point(b);
        raw.push_str(&format!(
            "0\nLINE\n5\n{:X}\n8\n{layer}\n10\n{}\n20\n{}\n30\n0\n11\n{}\n21\n{}\n31\n0\n",
            100 + i,
            a[0],
            a[1],
            b[0],
            b[1]
        ));
    }
    raw.push_str("0\nENDSEC\n0\nEOF\n");
    raw.into_bytes()
}
#[test]
#[ignore = "actual pinned local native DXF source carrier; no provider"]
fn actual_cross_file_dxf_nominal_registration() {
    let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
    let root = std::env::temp_dir().join(format!(
        "tomoai-cross-dxf-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let inputs = [
        (
            "arch",
            "A-GRID",
            grid(4, "A-GRID", |p| p.map(|x| x * 1000.)),
        ),
        (
            "struct",
            "S-AXIS",
            grid(6, "S-AXIS", |p| [14. - p[1], 5. + p[0]]),
        ),
        ("unknown", "U-GRID", grid(0, "U-GRID", |p| p)),
    ];
    let sources = inputs
        .iter()
        .map(|(id, layer, bytes)| {
            let path = root.join(format!("{id}.dxf"));
            fs::write(&path, bytes).unwrap();
            json!({"id":id,"path":path,"sha256":hash(bytes),"layer_selection":[layer]})
        })
        .collect::<Vec<_>>();
    let req = json!({"schema":"tomoai.dxf-reference-collection-request/1","native":native,"native_sha256":hash(&fs::read(&native).unwrap()),"out":root.join("collection"),"sources":sources});
    let result = tomoai_core::dxf_reference_collection::run_collection_request(
        &serde_json::to_vec(&req).unwrap(),
    )
    .unwrap();
    assert_eq!(result["sources"][0]["metres_per_source_unit"], 0.001);
    assert_eq!(result["sources"][1]["metres_per_source_unit"], 1.);
    assert_eq!(
        result["sources"][2]["state"],
        "native_source_unavailable_or_units_unresolved"
    );
    assert_eq!(result["automatic_nominal_mapping_count"], 1);
    let c = &result["cross_source_axis_candidates"][0];
    assert_eq!(c["actual_straight_line_counts"], json!([6, 6]));
    let r = &c["nominal_automatic_mapping"];
    assert_eq!(
        r["state"],
        "unique_nominal_axis_mapping_automatically_selected"
    );
    assert!((r["first_to_second"]["rotation_degrees"].as_f64().unwrap() - 90.).abs() < 1e-10);
    let t: Value = r["first_to_second"]["translation_m"].clone();
    assert_eq!(t, json!([14., 5.]));
    assert!(
        r["actual_two_landmark_transform_residual_m"]
            .as_f64()
            .unwrap()
            < 1e-9
    );
    let inverse: [[f64; 2]; 2] =
        serde_json::from_value(r["second_to_first"]["linear_matrix"].clone()).unwrap();
    let t: [f64; 2] =
        serde_json::from_value(r["second_to_first"]["translation_m"].clone()).unwrap();
    for a in [[0., 0.], [3., 4.], [7., 10.]] {
        let b = [14. - a[1], 5. + a[0]];
        let q = [
            inverse[0][0] * b[0] + inverse[0][1] * b[1] + t[0],
            inverse[1][0] * b[0] + inverse[1][1] * b[1] + t[1],
        ];
        assert!((q[0] - a[0]).abs() < 1e-9 && (q[1] - a[1]).abs() < 1e-9);
    }
    for (i, (id, _, bytes)) in inputs.iter().enumerate() {
        assert_eq!(&fs::read(root.join(format!("{id}.dxf"))).unwrap(), bytes);
        if i < 2 {
            let rows = result["sources"][i]["actual_selected_straight_rows"]
                .as_array()
                .unwrap();
            assert_eq!(rows.len(), 6);
            for row in rows {
                assert_eq!(row["source_record_reference"]["source_sha256"], hash(bytes));
                assert_eq!(
                    row["source_record_reference"]["native_receipt_sha256"],
                    result["sources"][i]["native_receipt_sha256"]
                );
            }
        }
    }
    assert_eq!(result["provider_calls"], 0);
    assert_eq!(result["geometry_written"], false);
    println!(
        "native multi-source DXF nominal map, independent landmark and source provenance proof: {}",
        root.display()
    );
}
