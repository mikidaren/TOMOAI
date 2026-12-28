//! Actual local native DXF record labels; not measured physical component truth.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf};

fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn run(source: &[u8], id: &str) -> Value {
    let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
    let root = std::env::temp_dir().join(format!(
        "tomoai-dxf-semantic-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let drawing = root.join("fixture.dxf");
    fs::write(&drawing, source).unwrap();
    let request = json!({
        "schema":"tomoai.dxf-semantic-inventory-request/1",
        "source_id":id,"drawing":drawing,"source_sha256":hash(source),
        "native":native,"native_sha256":hash(&fs::read(&native).unwrap()),
        "out":root.join("inventory"),"owner_nominal_level_m":3.0
    });
    let result = tomoai_core::dxf_semantic_inventory::run_inventory_request(
        &serde_json::to_vec(&request).unwrap(),
    )
    .unwrap();
    assert_eq!(fs::read(drawing).unwrap(), source);
    assert_eq!(result["all_native_pages_read"], true);
    assert_eq!(result["source_unchanged"], true);
    assert_eq!(result["geometry_written"], false);
    assert_eq!(result["provider_calls"], 0);
    println!("actual source inventory: {}", root.display());
    result
}

#[test]
#[ignore = "actual pinned local native DXF carrier; no provider"]
fn actual_native_generic_semantic_labels() {
    let labels = [
        ("S-BEAM", "beam"),
        ("S-SLAB", "slab"),
        ("S-FOOTING", "foundation"),
        ("A-ROOF", "roof"),
        ("S-COLUMN", "column"),
        ("A-WALL", "wall"),
        ("A-DOOR", "door"),
        ("A-WINDOW", "window"),
        ("A-CURTAINWALL", "curtain_wall"),
        ("A-STAIR", "stair"),
        ("A-RAILING", "railing"),
        ("DOORS_WINDOWS", ""),
        ("FURNITURE", ""),
        ("A-WALL-DIM", ""),
        ("MISC", ""),
    ];
    let mut dxf=format!("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n{}\n",labels.len());
    for (layer, _) in labels {
        dxf.push_str(&format!(
            "0\nLAYER\n2\n{layer}\n70\n0\n62\n7\n6\nCONTINUOUS\n"
        ));
    }
    dxf.push_str("0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    for (i, (layer, _)) in labels.iter().enumerate() {
        let x = i * 2000;
        dxf.push_str(&format!("0\nLWPOLYLINE\n5\n{:X}\n8\n{layer}\n90\n4\n70\n1\n10\n{x}\n20\n0\n10\n{}\n20\n0\n10\n{}\n20\n500\n10\n{x}\n20\n500\n",100+i,x+1000,x+1000));
    }
    // Two real source lines across a nominal 200mm wall band; no fabricated
    // closing edge, and a beam band independent of the single closed profile.
    for (i, (layer, y, width)) in [("A-WALL", 4000, 200), ("S-BEAM", 6000, 300)]
        .into_iter()
        .enumerate()
    {
        for (j, yy) in [y, y + width].into_iter().enumerate() {
            dxf.push_str(&format!(
                "0\nLINE\n5\n{:X}\n8\n{layer}\n10\n0\n20\n{yy}\n30\n0\n11\n4000\n21\n{yy}\n31\n0\n",
                0x200 + i * 2 + j
            ));
        }
    }
    dxf.push_str("0\nENDSEC\n0\nEOF\n");
    let result = run(dxf.as_bytes(), "generic");
    assert_eq!(result["source_record_count"], 19);
    assert_eq!(result["native_curve_count"], 64);
    assert_eq!(result["native_geometry_report_complete"], true);
    assert_eq!(
        result["single_candidate_record_counts_by_class"]
            .as_object()
            .unwrap()
            .len(),
        11
    );
    assert_eq!(
        result["single_candidate_record_counts_by_family"]
            .as_object()
            .unwrap()
            .len(),
        8
    );
    assert_eq!(result["ambiguous_geometry_records"], 1);
    assert_eq!(result["auxiliary_geometry_records"], 2);
    assert_eq!(result["unclassified_geometry_records"], 1);
    for row in result["semantic_records"].as_array().unwrap() {
        let layer = row["source_record_reference"]["layer"].as_str().unwrap();
        let expected = labels.iter().find(|(l, _)| *l == layer).unwrap().1;
        if expected.is_empty() {
            assert_ne!(row["semantic_state"], "single_semantic_layer_candidate");
        } else {
            assert_eq!(row["semantic_candidates"], json!([expected]));
            if row["source_record_reference"]["entity_kind"] == "LWPOLYLINE" {
                assert_eq!(row["geometry_basis"], "closed_planar_native_line_profile");
            } else {
                assert_eq!(row["geometry_basis"], "native_curve_evidence_only");
            }
            assert_ne!(
                row["source_record_reference"]["native_record_receipt_sha256"],
                Value::Null
            );
            assert_eq!(
                row["actual_native_segments"].as_array().unwrap().len(),
                if row["source_record_reference"]["entity_kind"] == "LWPOLYLINE" {
                    4
                } else {
                    1
                }
            );
        }
        assert_eq!(row["semantic_verified"], false);
    }
    let topo = &result["component_candidates"];
    assert_eq!(topo["classified_line_segments_grouped"], 52);
    let closed = topo["connected_line_candidates"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["nominal_exact_cardinal_rectangle_xy_m"].is_array())
        .count();
    assert_eq!(closed, 12);
    let bands = topo["parallel_band_candidates"].as_array().unwrap();
    assert_eq!(bands.len(), 2);
    for band in bands {
        let g = band["nominal_transverse_gap_m"].as_f64().unwrap();
        let expected = if band["semantic_candidates"] == json!(["wall"]) {
            0.2
        } else {
            0.3
        };
        assert!((g - expected).abs() < 1e-12);
        assert_eq!(
            band["source_segment_references"].as_array().unwrap().len(),
            2
        );
        assert_eq!(band["boundary_ends_verified"], false);
    }
}

#[test]
#[ignore = "optional locally retained CC BY 4.0 publisher DXF examples; no provider"]
fn actual_public_architectural_labels() {
    // hfrun/floorplan-sketch-to-dxf-samples, published layer counts only.
    let root = PathBuf::from(std::env::var_os("TOMOAI_PUBLIC_DXF_SEMANTIC_ROOT").unwrap());
    for (name, n, walls, mixed, aux, text) in [
        ("01_apartment_floor_plan", 571, 54, 110, 401, 6),
        ("04_office_layout_floorplan", 586, 54, 75, 445, 12),
    ] {
        let result = run(&fs::read(root.join(format!("{name}.dxf"))).unwrap(), name);
        assert_eq!(result["source_record_count"], n);
        assert_eq!(
            result["single_candidate_record_counts_by_class"]["wall"],
            walls
        );
        assert_eq!(result["ambiguous_geometry_records"], mixed);
        assert_eq!(result["auxiliary_geometry_records"], aux);
        assert_eq!(result["native_unadmitted_records"], text);
        assert_eq!(result["unclassified_geometry_records"], 0);
        assert_eq!(result["native_geometry_report_complete"], false);
    }
}
