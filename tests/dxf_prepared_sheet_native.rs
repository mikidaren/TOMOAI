//! Actual native prepared pages, per-sheet registration, scoped components,
//! width-aware nominal closed contours and shared native definitions.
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
fn make_drawing(reference: bool) -> Vec<u8> {
    let mut s=String::from("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n6\n");
    for layer in ["GRID", "G-SHET-NAME", "COLU", "LEVEL", "CL", "COLUMN-HOOP"] {
        s.push_str(&format!(
            "0\nLAYER\n2\n{layer}\n70\n0\n62\n7\n6\nCONTINUOUS\n"
        ));
    }
    s.push_str("0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    let mut id = 100;
    let map = |p: [i64; 2], offset: i64| {
        if reference {
            [p[0] + offset, p[1]]
        } else {
            [-p[1] + 25000, p[0] + 18000]
        }
    };
    let offsets: Vec<i64> = if reference { vec![0, 30000] } else { vec![0] };
    for offset in offsets {
        for (a, b, label, lpos) in [
            ([0, -1000], [0, 11000], "1", [0, -1300]),
            ([3000, -1000], [3000, 11000], "2", [3000, -1300]),
            ([7000, -1000], [7000, 11000], "3", [7000, -1300]),
            ([-1000, 0], [8000, 0], "A", [-1300, 0]),
            ([-1000, 4000], [8000, 4000], "B", [-1300, 4000]),
            ([-1000, 10000], [8000, 10000], "C", [-1300, 10000]),
        ] {
            if !reference {
                // Independently terminated four-sided structural axes. Native
                // source has no drawn interior crossing; opposing real labels
                // establish a nominal frame without fabricating source lines.
                let (mut p, mut q, mut r, mut t) = (a, a, b, b);
                let k = usize::from(a[0] == b[0]);
                p[k] -= 500;
                q[k] += 500;
                r[k] -= 500;
                t[k] += 500;
                let mut low = p;
                low[k] -= 100;
                let mut high = t;
                high[k] += 100;
                for (start, end, at) in [(p, q, low), (r, t, high)] {
                    let start = map(start, offset);
                    let end = map(end, offset);
                    let at = map(at, offset);
                    s.push_str(&format!("0\nLINE\n5\n{id:X}\n8\nGRID\n10\n{}\n20\n{}\n30\n0\n11\n{}\n21\n{}\n31\n0\n", start[0],start[1],end[0],end[1]));
                    id += 1;
                    s.push_str(&format!(
                        "0\nTEXT\n5\n{id:X}\n8\nGRID\n10\n{}\n20\n{}\n30\n0\n40\n200\n1\n{label}\n",
                        at[0], at[1]
                    ));
                    id += 1;
                }
                continue;
            }
            let a = map(a, offset);
            let b = map(b, offset);
            s.push_str(&format!(
                "0\nLINE\n5\n{id:X}\n8\nGRID\n10\n{}\n20\n{}\n30\n0\n11\n{}\n21\n{}\n31\n0\n",
                a[0], a[1], b[0], b[1]
            ));
            id += 1;
            if reference {
                let p = map(lpos, offset);
                s.push_str(&format!(
                    "0\nTEXT\n5\n{id:X}\n8\nGRID\n10\n{}\n20\n{}\n30\n0\n40\n200\n1\n{label}\n",
                    p[0], p[1]
                ));
                id += 1
            }
        }
        let p = map([3000, -2000], offset);
        let title = if reference && offset == 0 {
            "FIRST FLOOR PLAN"
        } else if reference {
            "SECOND FLOOR PLAN"
        } else {
            "FIRST FLOOR COLUMN PLAN"
        };
        s.push_str(&format!(
            "0\nTEXT\n5\n{id:X}\n8\nG-SHET-NAME\n10\n{}\n20\n{}\n30\n0\n40\n200\n1\n{title}\n",
            p[0], p[1]
        ));
        id += 1;
    }
    if !reference {
        // This is independent native source text, never inferred from body bounds.
        for (raw, x, y) in [
            ("STRUCTURAL LEVEL TABLE", 40000, 2000),
            ("floor", 40000, 1000),
            ("storey height (m)", 42000, 1000),
            ("elevation (m)", 44000, 1000),
            ("foundation top", 40000, 0),
            ("-0.45", 44000, 0),
            ("2", 40000, -1000),
            ("3.20", 44000, -1000),
            ("3.65", 42000, -500),
        ] {
            s.push_str(&format!(
                "0\nTEXT\n5\n{id:X}\n8\nLEVEL\n10\n{x}\n20\n{y}\n30\n0\n40\n200\n1\n{raw}\n"
            ));
            id += 1;
        }
        for i in 0..41i64 {
            let x = (i % 8) * 750 + 100;
            let y = (i / 8) * 1300 + 100;
            let size = if i == 40 { 100 } else { 100 + i * 10 };
            // Same nominal footprint dimensions as the first wide outline,
            // independently authored as a source-only planar face witness.
            if i == 40 {
                s.push_str(&format!("0\n3DFACE\n5\n{id:X}\n8\nCOLU\n70\n0\n"));
                id += 1;
                for (k, p) in [[x, y], [x + size, y], [x + size, y + 100], [x, y + 100]]
                    .into_iter()
                    .enumerate()
                {
                    let p = map(p, 0);
                    s.push_str(&format!(
                        "{}\n{}\n{}\n{}\n{}\n0\n",
                        10 + k,
                        p[0],
                        20 + k,
                        p[1],
                        30 + k
                    ));
                }
                continue;
            }
            let layer = if i == 39 { "CL" } else { "COLU" };
            s.push_str(&format!(
                "0\nLWPOLYLINE\n5\n{id:X}\n8\n{layer}\n90\n4\n70\n1\n"
            ));
            id += 1;
            if i == 0 {
                s.push_str("43\n20\n");
            }
            for p in [[x, y], [x + size, y], [x + size, y + 100], [x, y + 100]] {
                let p = map(p, 0);
                s.push_str(&format!("10\n{}\n20\n{}\n", p[0], p[1]));
            }
            if i == 39 {
                // The ambiguous outlined CL is only a column candidate when
                // its actual inner reinforcing hoop and sheet title agree.
                s.push_str(&format!(
                    "0\nLWPOLYLINE\n5\n{id:X}\n8\nCOLUMN-HOOP\n90\n4\n70\n1\n"
                ));
                id += 1;
                for p in [
                    [x + 20, y + 20],
                    [x + size - 20, y + 20],
                    [x + size - 20, y + 80],
                    [x + 20, y + 80],
                ] {
                    let p = map(p, 0);
                    s.push_str(&format!("10\n{}\n20\n{}\n", p[0], p[1]));
                }
            }
        }
    }
    s.push_str("0\nENDSEC\n0\nEOF\n");
    s.into_bytes()
}
#[test]
#[ignore = "actual pinned native prepared-page, planar face and wide-centerline carrier; no provider"]
fn actual_prepared_sheets_and_shared_native_components() {
    let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
    let native_sha = hash(&native);
    let root = std::env::temp_dir().join(format!(
        "tomoai-sheet-component-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    println!("actual generic prepared scope proof {}", root.display());
    let mut sources = Vec::new();
    for (name, reference) in [("architecture", true), ("structure", false)] {
        let drawing = root.join(format!("{name}.dxf"));
        fs::write(&drawing, make_drawing(reference)).unwrap();
        let source_sha = hash(&drawing);
        let cache = root.join(format!("{name}-cache"));
        let prepared = tomoai_core::dxf_prepared_pages::prepare_local_dxf_source_pages(
            &drawing,
            &source_sha,
            &native,
            &native_sha,
            Some("mm"),
            &cache,
        )
        .unwrap();
        let dir = root.join(format!("{name}-inventory"));
        let mut req = json!({"schema":"tomoai.dxf-semantic-inventory-request/1","source_id":name,"drawing":drawing,"source_sha256":source_sha,
            "native":native,"native_sha256":native_sha,"out":dir,"unit_assumption":"mm","prepared_pages":prepared["prepared"],"build_topology":false,"retain_all_actual_segments":false});
        if reference {
            req["sheet_anchor_hints"] = json!({"source_origin_xy_m":[0,0],"x_axis_labels":["1","3"],"y_axis_labels":["A","C"],"x_axis_span_m":7,"y_axis_span_m":10});
        }
        let inv = tomoai_core::dxf_semantic_inventory::run_inventory_request(
            &serde_json::to_vec(&req).unwrap(),
        )
        .unwrap();
        assert_eq!(inv["all_native_pages_read"], true);
        assert_eq!(inv["native_label_evidence"]["all_label_pages_read"], true);
        if reference {
            assert_eq!(
                inv["sheet_grid_scopes"]["sheet_grid_candidates"]
                    .as_array()
                    .unwrap()
                    .len(),
                2
            );
        } else {
            assert_eq!(inv["wide_centerline_candidate_records"], 1);
            assert_eq!(
                inv["sheet_grid_scopes"]["actual_orthogonal_intersections"],
                0
            );
            let recovered = inv["sheet_grid_scopes"]["sheet_grid_candidates"]
                .as_array()
                .unwrap();
            assert!(recovered.iter().any(|v| v["source_grid_basis"]
                == "four_sided_labelled_axis_stub_frame"
                && v["drawn_axis_intersection_verified"] == false));
        }
        let inventory = dir.join("semantic-inventory.json");
        sources.push(json!({"source_id":name,"drawing":drawing,"source_sha256":source_sha,"inventory":inventory,"inventory_sha256":hash(&inventory),"unit_assumption":"mm"}));
    }
    let reg_dir = root.join("registration");
    let req = json!({"schema":"tomoai.dxf-sheet-registration-request/1","native":native,"native_sha256":native_sha,"out":reg_dir,
        "reference_source_id":"architecture","sources":sources,"axis_match_tolerance_mm":1});
    let registration = tomoai_core::dxf_sheet_registration::run_registration_request(
        &serde_json::to_vec(&req).unwrap(),
    )
    .unwrap();
    let rows = registration["source_sheet_comparisons"].as_array().unwrap();
    assert_eq!(registration["unique_nominal_mapping_count"], 3);
    let selected = rows.iter().find(|r| r["source_id"] == "structure").unwrap();
    assert!(selected["comparison"]["nominal_mapping"].is_object());
    let level_dir = root.join("source-levels");
    let level_request = json!({"schema":"tomoai.dxf-source-level-table-request/1","native":native,"native_sha256":native_sha,"out":level_dir,"source":sources[1]});
    let levels = tomoai_core::dxf_level_tables::run_level_table_request(
        &serde_json::to_vec(&level_request).unwrap(),
    )
    .unwrap();
    assert_eq!(levels["actual_tables"].as_array().unwrap().len(), 1);
    let rows = levels["consensus_level_rows"].as_array().unwrap();
    assert!(rows.iter().any(|r| r["level_key"] == "foundation_top"
        && r["nominal_elevation_m"] == -0.45
        && r["table_role"] == "structural_elevation"));
    assert!(rows
        .iter()
        .any(|r| r["level_key"] == "floor_2" && r["nominal_elevation_m"] == 3.2));
    assert_eq!(
        levels["actual_tables"][0]["adjacent_height_evidence"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let level_path = level_dir.join("level-tables.json");
    let reg_path = reg_dir.join("sheet-registration.json");
    let request = json!({"schema":"tomoai.dxf-component-draft-request/1","native":native,"native_sha256":native_sha,"out":root.join("draft"),"sources":[],
        "scoped_registration":{"registration":reg_path,"registration_sha256":hash(&reg_path),"inventories":sources,"level_table_receipt":{"path":level_path,"sha256":hash(&level_path)},"selections":[{"source_id":"structure","sheet_grid_candidate_id":selected["sheet_grid_candidate_id"],"owner_nominal_level_m":0,"allowed_classes":["column"],"vertical_level_binding":{"mode":"span_structure_levels","lower_level_key":"foundation_top","upper_level_key":"floor_2"}}]},
        "vertical_rules":{},"allow_isolated_draft":true,"nominal_quantization_max_residual_mm":0.5});
    let draft =
        tomoai_core::dxf_component_draft::run_draft_request(&serde_json::to_vec(&request).unwrap())
            .unwrap();
    assert_eq!(draft["native_geometry_written"], true, "{draft}");
    assert_eq!(draft["planned_logical_instances"], 41);
    assert_eq!(draft["planned_unique_definitions"], 40);
    assert_eq!(
        draft["native_result"]["actual_occurrence_bounds_checked"],
        41
    );
    assert_eq!(
        draft["native_result"]["native_document"]["native_definition_count"],
        40
    );
    let components = draft["accepted_component_candidates"].as_array().unwrap();
    assert_eq!(
        components
            .iter()
            .filter(|c| c["geometry_basis"] == "closed_drawn_centerline_profile")
            .count(),
        1
    );
    let corroborated = components
        .iter()
        .filter(|c| c["source_role_context"].is_object())
        .collect::<Vec<_>>();
    assert_eq!(
        corroborated.len(),
        1,
        "only one source-supported CL candidate"
    );
    assert_eq!(
        corroborated[0]["source_role_context"]["reinforcement_source_segment_references"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    let planar = components
        .iter()
        .find(|c| c["geometry_basis"] == "actual_native_source_planar_fill_outline_candidate")
        .expect("native source-only planar face witness");
    assert!(planar["source_segment_references"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["native_planar_outline_evidence_receipt_sha256"].is_string()));
    assert!(components
        .iter()
        .all(|c| c["native_binding_verified"] == true));
    assert!(components
        .iter()
        .all(|c| c["nominal_world_bounds_mm"][0][2] == -450
            && c["nominal_world_bounds_mm"][1][2] == 3200
            && c["nominal_level_elevation_mm"] == 0
            && c["vertical_dimension_basis"] == "source_structural_span"));
    // Select a domain containing the complete first authored component, not a
    // clipped approximation. The ordinary whole-scope result above is retained.
    let first = &components[0]["nominal_world_bounds_mm"];
    let region = json!([[first[0][0], first[0][1]], [first[1][0], first[1][1]]]);
    let mut scoped = request.clone();
    scoped["out"] = json!(root.join("region-draft"));
    scoped["scoped_registration"]["selections"][0]["nominal_component_regions_mm"] =
        json!([region]);
    let subset =
        tomoai_core::dxf_component_draft::run_draft_request(&serde_json::to_vec(&scoped).unwrap())
            .unwrap();
    assert_eq!(subset["native_geometry_written"], true);
    assert_eq!(subset["planned_logical_instances"], 1);
    assert_eq!(
        subset["accepted_component_candidates"][0]["nominal_world_bounds_mm"],
        *first
    );
    assert_eq!(
        subset["accepted_component_candidates"][0]["actual_selected_nominal_region_mm"],
        region
    );
    assert_eq!(
        subset["unresolved_component_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .filter(
                |r| r["reason"] == "source_component_outside_or_crosses_selected_nominal_regions"
            )
            .count(),
        40
    );
    // A review hypothesis cannot replace an actual resolved automatic mapping.
    let mut override_request = request.clone();
    override_request["out"] = json!(root.join("invalid-review"));
    override_request["scoped_registration"]["review_alignment_proposals"] = json!([{"source_id":"structure","sheet_grid_candidate_id":selected["sheet_grid_candidate_id"],"linear_matrix":[[1,0],[0,1]],"translation_m":[0.,0.],"evidence":{"path":reg_path,"sha256":hash(&reg_path)}}]);
    assert!(tomoai_core::dxf_component_draft::run_draft_request(
        &serde_json::to_vec(&override_request).unwrap()
    )
    .is_err());
    let _ = Value::Null;
}
