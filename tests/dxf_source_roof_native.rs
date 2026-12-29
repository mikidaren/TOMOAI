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
fn structure_drawing() -> String {
    let mut s=String::from("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n5\n");
    for l in ["GRID", "G-SHET-NAME", "COLU", "S-LEVEL", "S-BEAM"] {
        s.push_str(&format!("0\nLAYER\n2\n{l}\n70\n0\n62\n7\n6\nCONTINUOUS\n"))
    }
    s.push_str("0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    let mut id = 100u32;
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
    for (x, l) in [(0, "1"), (3000, "2"), (8000, "3")] {
        line(
            &mut s,
            &mut id,
            "GRID",
            [x + 20000, -1000],
            [x + 20000, 11000],
        );
        label(&mut s, &mut id, "GRID", [x + 20000, -1300], l);
    }
    for (y, l) in [(0, "A"), (4000, "B"), (10000, "C")] {
        line(&mut s, &mut id, "GRID", [19000, y], [29000, y]);
        label(&mut s, &mut id, "GRID", [18700, y], l);
    }
    label(
        &mut s,
        &mut id,
        "G-SHET-NAME",
        [23000, -1800],
        "FLOOR 1 TO ROOF WALL AND COLUMN PLAN",
    );
    for (lo, hi) in [
        ([20700, 2000], [21100, 2300]),
        ([24200, 5000], [24500, 5300]),
    ] {
        let r = [lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]];
        for i in 0..4 {
            line(&mut s, &mut id, "COLU", r[i], r[(i + 1) % 4]);
        }
    }
    let beam = [[20700, 1900], [21100, 1900], [21100, 2500], [20700, 2500]];
    for i in 0..4 {
        line(&mut s, &mut id, "S-BEAM", beam[i], beam[(i + 1) % 4]);
    }
    label(
        &mut s,
        &mut id,
        "S-BEAM",
        [20800, 2100],
        "UPSTAND BEAM TOP ELEVATION +4.000m",
    );
    label(&mut s, &mut id, "S-BEAM", [20800, 2200], "B1 400x800");
    label(
        &mut s,
        &mut id,
        "S-BEAM",
        [24300, 5100],
        "WHEN ROOF BEAM IS UPSTAND, COLUMN SHOULD EXTEND TO BEAM TOP",
    );
    for (p, t) in [
        ([32000, 8000], "STRUCTURAL LEVEL TABLE"),
        ([32000, 7000], "LEVEL"),
        ([34000, 7000], "ELEVATION (m)"),
        ([32000, 6400], "1"),
        ([34000, 6400], "0.000"),
        ([32000, 5800], "ROOF"),
        ([34000, 5800], "4.500"),
    ] {
        label(&mut s, &mut id, "S-LEVEL", p, t);
    }
    s.push_str("0\nENDSEC\n0\nEOF\n");
    s
}
fn roof_beam_drawing() -> String {
    let mut s=String::from("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n3\n");
    for l in ["GRID", "G-SHET-NAME", "S-BEAM"] {
        s.push_str(&format!("0\nLAYER\n2\n{l}\n70\n0\n62\n7\n6\nCONTINUOUS\n"))
    }
    s.push_str("0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    let mut id = 100u32;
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
    for (x, l) in [(0, "1"), (3000, "2"), (8000, "3")] {
        line(
            &mut s,
            &mut id,
            "GRID",
            [x + 40000, -1000],
            [x + 40000, 11000],
        );
        label(&mut s, &mut id, "GRID", [x + 40000, -1300], l);
    }
    for (y, l) in [(0, "A"), (4000, "B"), (10000, "C")] {
        line(&mut s, &mut id, "GRID", [39000, y], [49000, y]);
        label(&mut s, &mut id, "GRID", [38700, y], l);
    }
    label(
        &mut s,
        &mut id,
        "G-SHET-NAME",
        [43000, -1800],
        "ROOF BEAM PLAN",
    );
    for (lo, hi, tag) in [
        ([40700, 2500], [42300, 2740], "WKL1 240x500"),
        ([44300, 6500], [46400, 6740], "WKL2 240x400"),
        ([44300, 8500], [46400, 8740], ""),
    ] {
        let r = [lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]];
        for i in 0..4 {
            line(&mut s, &mut id, "S-BEAM", r[i], r[(i + 1) % 4]);
        }
        if !tag.is_empty() {
            label(
                &mut s,
                &mut id,
                "S-BEAM",
                [(lo[0] + hi[0]) / 2, hi[1] + 80],
                tag,
            );
        }
    }
    label(
        &mut s,
        &mut id,
        "S-BEAM",
        [43000, 5000],
        "height follows slope",
    );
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
    let structure = root.join("structure.dxf");
    fs::write(&structure, structure_drawing()).unwrap();
    let structure_sha = hash(&structure);
    let cache = tomoai_core::dxf_prepared_pages::prepare_local_dxf_source_pages(
        &structure,
        &structure_sha,
        &native,
        &native_sha,
        Some("mm"),
        &root.join("structure-cache"),
    )
    .unwrap();
    let structural_dir = root.join("structure-inventory");
    let iq = json!({"schema":"tomoai.dxf-semantic-inventory-request/1","source_id":"structure","drawing":structure,"source_sha256":structure_sha,"native":native,"native_sha256":native_sha,"out":structural_dir,"unit_assumption":"mm","prepared_pages":cache["prepared"],"build_topology":false,"retain_all_actual_segments":false});
    let siv = tomoai_core::dxf_semantic_inventory::run_inventory_request(
        &serde_json::to_vec(&iq).unwrap(),
    )
    .unwrap();
    assert_eq!(siv["all_native_pages_read"], true);
    let si = structural_dir.join("semantic-inventory.json");
    let sp = json!({"source_id":"structure","drawing":structure,"source_sha256":structure_sha,"inventory":si,"inventory_sha256":hash(&si),"unit_assumption":"mm"});
    let beam_source = root.join("roof-beams.dxf");
    fs::write(&beam_source, roof_beam_drawing()).unwrap();
    let beam_source_sha = hash(&beam_source);
    let bp_cache = tomoai_core::dxf_prepared_pages::prepare_local_dxf_source_pages(
        &beam_source,
        &beam_source_sha,
        &native,
        &native_sha,
        Some("mm"),
        &root.join("roof-beam-cache"),
    )
    .unwrap();
    let bp_dir = root.join("roof-beam-inventory");
    let iq = json!({"schema":"tomoai.dxf-semantic-inventory-request/1","source_id":"roof-beams","drawing":beam_source,"source_sha256":beam_source_sha,"native":native,"native_sha256":native_sha,"out":bp_dir,"unit_assumption":"mm","prepared_pages":bp_cache["prepared"],"build_topology":false,"retain_all_actual_segments":false});
    let biv = tomoai_core::dxf_semantic_inventory::run_inventory_request(
        &serde_json::to_vec(&iq).unwrap(),
    )
    .unwrap();
    assert_eq!(biv["all_native_pages_read"], true);
    let bi = bp_dir.join("semantic-inventory.json");
    let beam_pin = json!({"source_id":"roof-beams","drawing":beam_source,"source_sha256":beam_source_sha,"inventory":bi,"inventory_sha256":hash(&bi),"unit_assumption":"mm"});
    let out = root.join("registration");
    let r = json!({"schema":"tomoai.dxf-sheet-registration-request/1","native":native,"native_sha256":native_sha,"out":out,"reference_source_id":"architecture","sources":[src,sp,beam_pin],"axis_match_tolerance_mm":1});
    let reg = tomoai_core::dxf_sheet_registration::run_registration_request(
        &serde_json::to_vec(&r).unwrap(),
    )
    .unwrap();
    assert_eq!(reg["unique_nominal_mapping_count"], 3);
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
    let rf = root.join("draft/component-draft.json");
    let evdir = root.join("roof-beam-evidence");
    let eq = json!({"schema":"tomoai.dxf-roof-beam-draft-request/1","structure":beam_pin,"registration":path,"registration_sha256":hash(&path),"roof_draft":rf,"roof_draft_sha256":hash(&rf),"native":native,"native_sha256":native_sha,"out":evdir,"allow_nominal_slope_top":true});
    let ev =
        tomoai_core::dxf_source_roof::run_roof_beams_request(&serde_json::to_vec(&eq).unwrap())
            .unwrap();
    let actual = ev["actual_candidates"].as_array().unwrap();
    assert!(actual.len() >= 3);
    let ep = evdir.join("roof-beam-source-evidence.json");
    let mq = json!({"schema":"tomoai.dxf-roof-beam-material-request/1","source_evidence":ep,"source_evidence_sha256":hash(&ep),"native":native,"native_sha256":native_sha,"out":root.join("roof-beam-material")});
    let bm = tomoai_core::dxf_source_roof::run_roof_beam_material_request(
        &serde_json::to_vec(&mq).unwrap(),
    )
    .unwrap();
    assert_eq!(bm["native_geometry_written"], true);
    assert_eq!(
        bm["accepted_component_candidates"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(bm["level_elevations_mm"][0]["elevation_mm"], 3000);
    assert!(bm["unresolved_component_candidates"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["reason"] == "local_source_section_depth_unresolved"));
    assert_eq!(hash(&beam_source), beam_source_sha);
    let td = root.join("levels");
    let rq = json!({"schema":"tomoai.dxf-source-level-table-request/1","native":native,"native_sha256":native_sha,"out":td,"source":sp});
    let levels =
        tomoai_core::dxf_level_tables::run_level_table_request(&serde_json::to_vec(&rq).unwrap())
            .unwrap();
    assert!(levels["consensus_level_rows"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["level_key"] == "floor_1" && r["nominal_elevation_m"] == 0.));
    let lt = td.join("level-tables.json");
    let rf = root.join("draft/component-draft.json");
    let bs = reg["source_sheet_comparisons"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["source_id"] == "structure")
        .unwrap()["sheet_grid_candidate_id"]
        .clone();
    let beam_dir = root.join("beam-draft");
    let br = json!({"schema":"tomoai.dxf-component-draft-request/1","native":native,"native_sha256":native_sha,"out":beam_dir,"sources":[],"scoped_registration":{"registration":path,"registration_sha256":hash(&path),"inventories":[src,sp],"selections":[{"source_id":"structure","sheet_grid_candidate_id":bs,"owner_nominal_level_m":0,"allowed_classes":["beam"]}]},"vertical_rules":{"beam":{"base_offset_mm":3200,"height_mm":800}},"allow_isolated_draft":true,"nominal_quantization_max_residual_mm":0.5});
    let beam =
        tomoai_core::dxf_component_draft::run_draft_request(&serde_json::to_vec(&br).unwrap())
            .unwrap();
    assert_eq!(beam["native_geometry_written"], true);
    assert_eq!(
        beam["accepted_component_candidates"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let bp = beam_dir.join("component-draft.json");
    let cr = json!({"schema":"tomoai.dxf-roof-column-draft-request/1","structure":sp,"registration":path,"registration_sha256":hash(&path),"level_table":lt,"level_table_sha256":hash(&lt),"roof_draft":rf,"roof_draft_sha256":hash(&rf),"native":native,"native_sha256":native_sha,"out":root.join("columns"),"owner_nominal_level_mm":0,"receiving_beam_drafts":[{"path":bp,"sha256":hash(&bp)}]});
    let cols =
        tomoai_core::dxf_source_roof::run_roof_columns_request(&serde_json::to_vec(&cr).unwrap())
            .unwrap();
    assert_eq!(cols["native_geometry_written"], true);
    assert_eq!(
        cols["accepted_component_candidates"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(cols["native_result"]["actual_occurrence_bounds_checked"], 2);
    assert!(cols["accepted_component_candidates"]
        .as_array()
        .unwrap()
        .iter()
        .all(|c| c["actual_roof_corner_heights_mm"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v != &c["actual_roof_corner_heights_mm"][0])));
    let colrows = cols["accepted_component_candidates"].as_array().unwrap();
    let up = colrows
        .iter()
        .find(|c| c["vertical_dimension_basis"] == "actual_source_upstand_receiving_beam_top")
        .unwrap();
    assert_eq!(
        up["nominal_receiving_corner_heights_mm"],
        json!([4000, 4000, 4000, 4000])
    );
    assert_eq!(
        up["actual_receiving_upstand_evidence"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let other = colrows
        .iter()
        .find(|c| {
            c["vertical_dimension_basis"] == "nominal_source_roof_slab_top_upstand_unverified"
        })
        .unwrap();
    assert_ne!(
        other["nominal_receiving_corner_heights_mm"],
        json!([4000, 4000, 4000, 4000])
    );
    assert_eq!(hash(&structure), structure_sha);
    println!("actual generic roof source proof {}", root.display());
}
