use serde_json::{json, Value};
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
fn source(include_title: bool) -> Vec<u8> {
    let mut s=String::from("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n3\n");
    for l in ["WALL", "AXIS", "G-SHET-NAME"] {
        s.push_str(&format!("0\nLAYER\n2\n{l}\n70\n0\n62\n7\n6\nCONTINUOUS\n"));
    }
    s.push_str("0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    let mut id = 100;
    for offset in [0, 50000] {
        for i in 0..20 {
            let x = offset + (i % 5) * 400;
            let y = (i / 5) * 500;
            s.push_str(&format!(
                "0\nLINE\n5\n{id:X}\n8\nWALL\n10\n{x}\n20\n{y}\n30\n0\n11\n{}\n21\n{y}\n31\n0\n",
                x + 1000
            ));
            id += 1;
        }
        for (a, b) in [
            ([0, -2000], [0, -1000]),
            ([500, -500], [2000, -500]),
            ([2000, -2000], [2000, -1000]),
        ] {
            s.push_str(&format!(
                "0\nLINE\n5\n{id:X}\n8\nAXIS\n10\n{}\n20\n{}\n30\n0\n11\n{}\n21\n{}\n31\n0\n",
                a[0] + offset,
                a[1],
                b[0] + offset,
                b[1]
            ));
            id += 1;
        }
    }
    if include_title {
        s.push_str(&format!(
        "0\nTEXT\n5\n{id:X}\n8\nG-SHET-NAME\n10\n9000\n20\n1000\n30\n0\n40\n200\n1\nFLOOR PLAN\n"
    ));
    }
    s.push_str("0\nENDSEC\n0\nEOF\n");
    s.into_bytes()
}
#[test]
#[ignore = "actual native source page carrier"]
fn actual_frameless_disconnected_axis_roi() {
    let root = PathBuf::from(std::env::var_os("TOMOAI_SPATIAL_ROI_OUT").unwrap());
    fs::create_dir(&root).unwrap();
    let drawing = root.join("generic.dxf");
    let bytes = source(true);
    fs::write(&drawing, &bytes).unwrap();
    let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
    let native_sha = hash(&native);
    let sha = hash(&drawing);
    let prepared = tomoai_core::dxf_prepared_pages::prepare_local_dxf_source_pages(
        &drawing,
        &sha,
        &native,
        &native_sha,
        Some("mm"),
        &root.join("pages"),
    )
    .unwrap();
    let req = json!({"schema":"tomoai.dxf-semantic-inventory-request/1","native":native,"native_sha256":native_sha,
        "source_id":"generic","drawing":drawing,"source_sha256":sha,"out":root.join("inventory"),"unit_assumption":"mm",
        "prepared_pages":prepared["prepared"],"build_topology":false,"retain_all_actual_segments":false});
    let inv = tomoai_core::dxf_semantic_inventory::run_inventory_request(
        &serde_json::to_vec(&req).unwrap(),
    )
    .unwrap();
    assert_eq!(inv["all_native_pages_read"], true);
    assert_eq!(
        inv["sheet_grid_scopes"]["actual_orthogonal_intersections"],
        0
    );
    let path = root.join("inventory/semantic-inventory.json");
    let request = json!({"inventory":path,"inventory_sha256":hash(&path),"out":root.join("roi"),"fallback_only":true});
    let result = tomoai_core::dxf_spatial_roi_candidates::run_request(
        &serde_json::to_vec(&request).unwrap(),
    )
    .unwrap();
    assert_eq!(result["eligible_segment_count"], 46);
    assert_eq!(result["title_roi_count"], 1);
    assert_eq!(result["decision"]["needed"], true);
    let v: Value =
        serde_json::from_slice(&fs::read(root.join("roi/spatial-roi-candidates.json")).unwrap())
            .unwrap();
    for l in v["levels"].as_array().unwrap() {
        assert_eq!(l["assigned_eligible_segment_count"], 46);
        assert!(l["candidate_count"].as_u64().unwrap() >= 2);
        for c in l["candidates"].as_array().unwrap() {
            assert!(
                c["bounds_xy_m"][2].as_f64().unwrap() - c["bounds_xy_m"][0].as_f64().unwrap() < 10.
            );
        }
    }
    assert_eq!(v["axes_extended"], false);
    assert_eq!(v["physical_registration_verified"], false);
    assert_eq!(
        v["title_rois"][0]["neighborhood_candidates"][0]["member_segment_indices"]
            .as_array()
            .unwrap()
            .len(),
        16
    );
    assert!(
        v["title_rois"][0]["neighborhood_candidates"][0]["bounds_xy_m"][2]
            .as_f64()
            .unwrap()
            < 20.
    );
    assert_eq!(fs::read(drawing).unwrap(), bytes);
}

#[test]
#[ignore = "actual generic case source processing with missing grid scope"]
fn actual_case_spatial_fallback() {
    let root = PathBuf::from(std::env::var_os("TOMOAI_SPATIAL_CASE_OUT").unwrap());
    fs::create_dir(&root).unwrap();
    let case = root.join("case");
    fs::create_dir_all(case.join("input")).unwrap();
    for (f, title) in [("architecture.dxf", true), ("structure.dxf", false)] {
        fs::write(case.join("input").join(f), source(title)).unwrap();
    }
    fs::write(
        case.join("instruction.md"),
        "Drawing units: mm. Positive X from axis 1 to axis 2. Positive Y from axis A to axis B.",
    )
    .unwrap();
    let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
    let value = json!({"case_root":case,"out":root.join("prepared"),"native":native,
        "native_sha256":hash(&native),"axis_match_tolerance_mm":1});
    let r = tomoai_core::dxf_case_pipeline::run_case_sources(value).unwrap();
    assert_eq!(r["state"], "full_case_sources_ready", "{r}");
    assert_eq!(r["registration_state"], "unresolved_reference_scope");
    assert_eq!(r["native_geometry_written"], false);
    for s in r["source_results"].as_array().unwrap() {
        let f = &s["spatial_roi_fallback"];
        assert_eq!(f["state"], "advisory_navigation_candidates", "{s}");
        assert_eq!(f["decision"]["existing_grid_scope_count"], 0);
        assert_eq!(f["eligible_segment_count"], 46);
        assert_eq!(f["coarse_candidates"].as_array().unwrap().len(), 2);
        let p = PathBuf::from(f["receipt_root"].as_str().unwrap())
            .join(f["receipt_leaf"].as_str().unwrap());
        assert_eq!(hash(&p), f["receipt_sha256"]);
        assert_eq!(
            f["title_roi_count"],
            if s["source_id"] == "architectural" {
                1
            } else {
                0
            }
        );
    }
}
