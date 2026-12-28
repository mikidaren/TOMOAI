use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};
fn hash(p: &Path) -> String {
    Sha256::digest(fs::read(p).unwrap())
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn drawing() -> String {
    let mut s=String::from("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n5\n");
    for l in ["GRID", "G-SHET-NAME", "ROOF", "ELEV", "TEXT"] {
        s.push_str(&format!("0\nLAYER\n2\n{l}\n70\n0\n62\n7\n6\nCONTINUOUS\n"))
    }
    s.push_str("0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    fn line(s: &mut String, id: &mut u32, l: &str, a: [i64; 2], b: [i64; 2]) {
        s.push_str(&format!(
            "0\nLINE\n5\n{:X}\n8\n{l}\n10\n{}\n20\n{}\n30\n0\n11\n{}\n21\n{}\n31\n0\n",
            *id, a[0], a[1], b[0], b[1]
        ));
        *id += 1
    }
    fn label(s: &mut String, id: &mut u32, l: &str, a: [i64; 2], t: &str) {
        s.push_str(&format!(
            "0\nTEXT\n5\n{:X}\n8\n{l}\n10\n{}\n20\n{}\n30\n0\n40\n100\n1\n{t}\n",
            *id, a[0], a[1]
        ));
        *id += 1
    }
    let mut id = 100;
    for (x, l) in [(0, "1"), (3000, "2"), (8000, "3")] {
        line(&mut s, &mut id, "GRID", [x, -1000], [x, 11000]);
        label(&mut s, &mut id, "GRID", [x, -1300], l);
    }
    for (y, l) in [(0, "A"), (4000, "B"), (10000, "C")] {
        line(&mut s, &mut id, "GRID", [-1000, y], [9000, y]);
        label(&mut s, &mut id, "GRID", [-1300, y], l);
    }
    label(&mut s, &mut id, "G-SHET-NAME", [3000, -1800], "ROOF PLAN");
    for (a, b) in [
        ([0, 0], [3000, 0]),
        ([3000, 0], [8000, 0]),
        ([8000, 0], [8000, 10000]),
        ([8000, 10000], [3000, 10000]),
        ([3000, 10000], [0, 10000]),
        ([0, 10000], [0, 0]),
        ([3000, 0], [3000, 10000]),
    ] {
        line(&mut s, &mut id, "ROOF", a, b)
    }
    for (x, z) in [(0, "3.000"), (3000, "4.500"), (8000, "3.000")] {
        for y in [2000, 7000] {
            line(&mut s, &mut id, "ELEV", [x, y], [x - 150, y + 150]);
            line(&mut s, &mut id, "ELEV", [x, y], [x + 150, y + 150]);
            line(
                &mut s,
                &mut id,
                "ELEV",
                [x - 150, y + 150],
                [x + 150, y + 150],
            );
            label(&mut s, &mut id, "TEXT", [x - 100, y + 190], z);
        }
    }
    s.push_str("0\nENDSEC\n0\nEOF\n");
    s
}
#[test]
#[ignore = "actual pinned native DXF+roof BRep, no provider"]
fn actual_generic_roof_marker_to_native_planar_products() {
    let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
    let native_sha = hash(&native);
    let root = std::env::temp_dir().join(format!(
        "tomoai-generic-source-roof-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let source = root.join("roof.dxf");
    fs::write(&source, drawing()).unwrap();
    let sha = hash(&source);
    let prepared = tomoai_core::dxf_prepared_pages::prepare_local_dxf_source_pages(
        &source,
        &sha,
        &native,
        &native_sha,
        Some("mm"),
        &root.join("cache"),
    )
    .unwrap();
    let dir = root.join("inventory");
    let req = json!({"schema":"tomoai.dxf-semantic-inventory-request/1","source_id":"architecture","drawing":source,"source_sha256":sha,"native":native,"native_sha256":native_sha,"out":dir,"unit_assumption":"mm","prepared_pages":prepared["prepared"],"build_topology":false,"retain_all_actual_segments":false,"sheet_anchor_hints":{"source_origin_xy_m":[0,0],"x_axis_labels":["1","3"],"y_axis_labels":["A","C"],"x_axis_span_m":8,"y_axis_span_m":10}});
    let inv = tomoai_core::dxf_semantic_inventory::run_inventory_request(
        &serde_json::to_vec(&req).unwrap(),
    )
    .unwrap();
    assert_eq!(inv["all_native_pages_read"], true);
    let inventory = dir.join("semantic-inventory.json");
    let src = json!({"source_id":"architecture","drawing":source,"source_sha256":sha,"inventory":inventory,"inventory_sha256":hash(&inventory),"unit_assumption":"mm"});
    let out = root.join("registration");
    let r = json!({"schema":"tomoai.dxf-sheet-registration-request/1","native":native,"native_sha256":native_sha,"out":out,"reference_source_id":"architecture","sources":[src],"axis_match_tolerance_mm":1});
    let reg = tomoai_core::dxf_sheet_registration::run_registration_request(
        &serde_json::to_vec(&r).unwrap(),
    )
    .unwrap();
    assert_eq!(reg["unique_nominal_mapping_count"], 1);
    let path = out.join("sheet-registration.json");
    let req = json!({"schema":"tomoai.dxf-source-roof-draft-request/1","architecture":src,"structure":null,"registration":path,"registration_sha256":hash(&path),"native":native,"native_sha256":native_sha,"out":root.join("draft"),"adjustable_default_vertical_thickness_mm":160});
    let actual =
        tomoai_core::dxf_source_roof::run_roof_request(&serde_json::to_vec(&req).unwrap()).unwrap();
    assert_eq!(actual["native_geometry_written"], true);
    assert_eq!(
        actual["accepted_component_candidates"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        actual["native_result"]["actual_occurrence_bounds_checked"],
        2
    );
    assert!(actual["source_elevation_fit_residual_mm"].as_f64().unwrap() < 1e-6);
    assert_eq!(actual["measurement_verified"], false);
    assert_eq!(hash(&source), sha);
    let receipt: Value =
        serde_json::from_slice(&fs::read(root.join("draft/source-roof-binding.json")).unwrap())
            .unwrap();
    assert_eq!(receipt["marker_proofs"].as_array().unwrap().len(), 6);
    assert_eq!(
        receipt["nominal_shared_vertex_elevations_mm"]
            .as_array()
            .unwrap()
            .len(),
        6
    );
    println!("actual generic roof source proof {}", root.display());
}
