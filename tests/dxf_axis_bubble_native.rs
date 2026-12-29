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
fn plan(rotated: bool) -> String {
    let mut s=String::from("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n3\n");
    for l in ["GRID", "ANNO", "TITLE"] {
        s.push_str(&format!("0\nLAYER\n2\n{l}\n70\n0\n62\n7\n6\nCONTINUOUS\n"));
    }
    s.push_str("0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    let map = |p: [i64; 2]| {
        if rotated {
            [42000 - p[1], 23000 + p[0]]
        } else {
            [17000 + p[0], 11000 + p[1]]
        }
    };
    let mut id = 100;
    for (a, b, name, ends) in [
        ([0, -700], [0, 8900], "G", [[0, -1000], [0, 9200]]),
        (
            [3500, -700],
            [3500, 8900],
            "H",
            [[3500, -1000], [3500, 9200]],
        ),
        (
            [9000, -700],
            [9000, 8900],
            "K",
            [[9000, -1000], [9000, 9200]],
        ),
        ([-700, 0], [9700, 0], "8", [[-1000, 0], [10000, 0]]),
        (
            [-700, 2800],
            [9700, 2800],
            "9",
            [[-1000, 2800], [10000, 2800]],
        ),
        (
            [-700, 8200],
            [9700, 8200],
            "12",
            [[-1000, 8200], [10000, 8200]],
        ),
    ] {
        let a = map(a);
        let b = map(b);
        s.push_str(&format!(
            "0\nLINE\n5\n{id:X}\n8\nGRID\n10\n{}\n20\n{}\n30\n0\n11\n{}\n21\n{}\n31\n0\n",
            a[0], a[1], b[0], b[1]
        ));
        id += 1;
        for p in ends {
            let p = map(p);
            s.push_str(&format!(
                "0\nCIRCLE\n5\n{id:X}\n8\nGRID\n10\n{}\n20\n{}\n30\n0\n40\n200\n",
                p[0], p[1]
            ));
            id += 1;
            s.push_str(&format!(
                "0\nTEXT\n5\n{id:X}\n8\nANNO\n10\n{}\n20\n{}\n30\n0\n40\n100\n1\n{name}\n",
                p[0], p[1]
            ));
            id += 1;
        }
    }
    let p = map([3500, -1800]);
    s.push_str(&format!(
        "0\nTEXT\n5\n{id:X}\n8\nTITLE\n10\n{}\n20\n{}\n30\n0\n40\n200\n1\nFIRST FLOOR PLAN\n",
        p[0], p[1]
    ));
    id += 1;
    // Short generic annotation on an axis does not become an axis label.
    let p = map([3500, 600]);
    s.push_str(&format!(
        "0\nTEXT\n5\n{id:X}\n8\nANNO\n10\n{}\n20\n{}\n30\n0\n40\n100\n1\n99\n",
        p[0], p[1]
    ));
    s.push_str("0\nENDSEC\n0\nEOF\n");
    s
}
#[test]
#[ignore = "actual native cross-layer axis circles + relative owner reference, no provider"]
fn actual_cross_layer_axis_bubble_and_relative_owner() {
    let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
    let root = std::env::temp_dir().join(format!(
        "tomoai-mixed-axis-bubbles-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let case = root.join("case");
    fs::create_dir_all(&case).unwrap();
    fs::write(case.join("architecture.dxf"), plan(false)).unwrap();
    fs::write(case.join("structure.dxf"), plan(true)).unwrap();
    fs::write(case.join("instruction.md"),"图纸是毫米；以首层建筑平面G轴与8轴交点为平面原点，G→K轴为正X、8→12轴为正Y，首层建筑完成面±0.000为Z=0。").unwrap();
    let out = root.join("prepared");
    let result=tomoai_core::dxf_case_pipeline::run_case_sources(json!({"case_root":case,"out":out,"native":native,"native_sha256":hash(&native),"axis_match_tolerance_mm":1})).unwrap();
    assert_eq!(
        result["registration_state"],
        "nominal_candidates_ready",
        "{}: {result}",
        root.display()
    );
    assert_eq!(
        result["reference_selection"]["title_matching_candidate_count"],
        1
    );
    let input: Value =
        serde_json::from_slice(&fs::read(out.join("case-input/case-inputs.json")).unwrap())
            .unwrap();
    assert_eq!(input["owner_hints"]["instruction_unit_assumption"], "mm");
    assert!(input["owner_hints"]["sheet_anchor_hints"]["source_origin_xy_m"].is_null());
    assert_eq!(
        input["owner_hints"]["sheet_anchor_hints"]["x_axis_labels"],
        json!(["G", "K"])
    );
    assert_eq!(
        input["owner_hints"]["sheet_anchor_hints"]["y_axis_labels"],
        json!(["8", "12"])
    );
    assert_eq!(
        input["owner_hints"]["finished_level_elevations"][0]["elevation_m"],
        0.
    );
    for source in ["architectural", "structural"] {
        let inv: Value = serde_json::from_slice(
            &fs::read(out.join(format!("{source}-inventory/semantic-inventory.json"))).unwrap(),
        )
        .unwrap();
        let scopes = inv["sheet_grid_scopes"]["sheet_grid_candidates"]
            .as_array()
            .unwrap();
        assert_eq!(scopes.len(), 1);
        let labels = scopes[0]["located_axis_labels"].as_array().unwrap();
        assert_eq!(labels.len(), 6);
        assert!(labels.iter().all(|r| r["label"] != "99"
            && r["occurrences"].as_array().unwrap().len() == 2
            && r["occurrences"]
                .as_array()
                .unwrap()
                .iter()
                .all(
                    |e| e["source"]["axis_bubble_evidence"]["source_circle_reference"]
                        ["native_curve_receipt_sha256"]
                        .is_string()
                )));
    }
    let reg: Value = serde_json::from_slice(
        &fs::read(out.join("registration/sheet-registration.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(reg["unique_nominal_mapping_count"], 2);
    assert_eq!(
        reg["reference_nominal_mapping"]["actual_grid_intersection_xy_m"],
        json!([17., 11.])
    );
    assert_eq!(
        reg["reference_nominal_mapping"]["physical_registration_verified"],
        false
    );
    // English equivalent retains the named zero without claiming source XY.
    let english_case = root.join("english-case");
    fs::create_dir(&english_case).unwrap();
    fs::copy(
        case.join("architecture.dxf"),
        english_case.join("architecture.dxf"),
    )
    .unwrap();
    fs::copy(
        case.join("structure.dxf"),
        english_case.join("structure.dxf"),
    )
    .unwrap();
    fs::write(english_case.join("instruction.md"),"Drawing units: mm. Use the first floor plan. Intersection of axis G and axis 8 as the plan origin. Positive X from G to K. Positive Y from 8 to 12. First floor finished level ±0.000 is Z=0.").unwrap();
    let english = tomoai_core::dxf_case_input::run_case_request(
        json!({"case_root":english_case,"out":root.join("english")}),
    )
    .unwrap();
    assert!(english["owner_hints"]["sheet_anchor_hints"]["source_origin_xy_m"].is_null());
    assert_eq!(
        english["owner_hints"]["sheet_anchor_hints"]["x_axis_labels"],
        json!(["G", "K"])
    );
    assert_eq!(
        english["owner_hints"]["sheet_anchor_hints"]["y_axis_labels"],
        json!(["8", "12"])
    );
    assert_eq!(
        english["owner_hints"]["finished_level_elevations"][0]["elevation_m"],
        0.
    );
    println!("actual cross-layer bubble proof {}", root.display());
}
