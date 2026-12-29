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
fn line(s: &mut String, id: &mut u32, l: &str, a: [i64; 2], b: [i64; 2]) {
    s.push_str(&format!(
        "0\nLINE\n5\n{:X}\n8\n{l}\n10\n{}\n20\n{}\n30\n0\n11\n{}\n21\n{}\n31\n0\n",
        *id, a[0], a[1], b[0], b[1]
    ));
    *id += 1
}
fn text(s: &mut String, id: &mut u32, l: &str, a: [i64; 2], t: &str) {
    s.push_str(&format!(
        "0\nTEXT\n5\n{:X}\n8\n{l}\n10\n{}\n20\n{}\n30\n0\n40\n100\n1\n{t}\n",
        *id, a[0], a[1]
    ));
    *id += 1
}
fn rect(s: &mut String, id: &mut u32, l: &str, lo: [i64; 2], hi: [i64; 2]) {
    let v = [lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]];
    for i in 0..4 {
        line(s, id, l, v[i], v[(i + 1) % 4]);
    }
}
fn drawing() -> String {
    let mut s=String::from("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n5\n");
    for l in ["GRID", "G-SHET-NAME", "A-WALL", "A-DOOR", "TABLE"] {
        s.push_str(&format!("0\nLAYER\n2\n{l}\n70\n0\n62\n7\n6\nCONTINUOUS\n"))
    }
    s.push_str("0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n5\n20\n8\n0\n2\nDOOR_A\n70\n0\n10\n0\n20\n0\n30\n0\n3\nDOOR_A\n");
    let mut id = 100;
    rect(&mut s, &mut id, "A-DOOR", [0, 80], [900, 120]);
    text(&mut s, &mut id, "A-DOOR", [250, 150], "D1");
    s.push_str("0\nENDBLK\n5\n21\n8\n0\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    for (x, l) in [(0, "1"), (3000, "2"), (8000, "3")] {
        line(&mut s, &mut id, "GRID", [x, -1000], [x, 11000]);
        text(&mut s, &mut id, "GRID", [x, -1300], l);
    }
    for (y, l) in [(0, "A"), (4000, "B"), (10000, "C")] {
        line(&mut s, &mut id, "GRID", [-1000, y], [9000, y]);
        text(&mut s, &mut id, "GRID", [-1300, y], l);
    }
    text(
        &mut s,
        &mut id,
        "G-SHET-NAME",
        [3000, -1800],
        "FIRST FLOOR PLAN",
    );
    rect(&mut s, &mut id, "A-WALL", [500, 1000], [1800, 1200]);
    rect(&mut s, &mut id, "A-WALL", [2700, 1000], [4500, 1200]);
    s.push_str(&format!("0\nINSERT\n5\n{id:X}\n8\nA-DOOR\n2\nDOOR_A\n10\n1800\n20\n1000\n30\n0\n41\n1\n42\n1\n43\n1\n50\n0\n"));
    id += 1;
    // A distinct true schedule with named header columns and real merged-cell boundaries.
    for (a, t) in [
        ([11000, 7000], "TYPE"),
        ([12000, 7000], "MARK"),
        ([13000, 7000], "OPENING SIZE"),
        ([13500, 7000], "(mm)"),
        ([11000, 6300], "DOOR"),
        ([12000, 6300], "D1"),
        ([13000, 6300], "900x2100"),
    ] {
        text(&mut s, &mut id, "TABLE", a, t)
    }
    for y in [6700, 6000] {
        line(&mut s, &mut id, "TABLE", [10700, y], [14300, y]);
    }
    s.push_str("0\nENDSEC\n0\nEOF\n");
    s
}
#[test]
#[ignore = "actual pinned native source + wall aperture native correction/append, no provider"]
fn actual_generic_source_wall_aperture_and_retirement() {
    let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
    let native_sha = hash(&native);
    let root = std::env::temp_dir().join(format!(
        "tomoai-generic-wall-host-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let source = root.join("wall.dxf");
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
    let reg_dir = root.join("registration");
    let r = json!({"schema":"tomoai.dxf-sheet-registration-request/1","native":native,"native_sha256":native_sha,"out":reg_dir,"reference_source_id":"architecture","sources":[src],"axis_match_tolerance_mm":1});
    let reg = tomoai_core::dxf_sheet_registration::run_registration_request(
        &serde_json::to_vec(&r).unwrap(),
    )
    .unwrap();
    assert_eq!(reg["unique_nominal_mapping_count"], 1);
    let scope = &reg["source_sheet_comparisons"][0]["sheet_grid_candidate_id"];
    let reg_path = reg_dir.join("sheet-registration.json");
    let d = root.join("initial");
    let req = json!({"schema":"tomoai.dxf-component-draft-request/1","native":native,"native_sha256":native_sha,"out":d,"sources":[],"scoped_registration":{"registration":reg_path,"registration_sha256":hash(&reg_path),"inventories":[src],"selections":[{"source_id":"architecture","sheet_grid_candidate_id":scope,"owner_nominal_level_m":0,"allowed_classes":["wall","door"]}]},"vertical_rules":{"wall":{"base_offset_mm":0,"height_mm":3000},"door":{"base_offset_mm":0,"height_mm":2100}},"allow_isolated_draft":true,"nominal_quantization_max_residual_mm":0.5,"join_overlapping_material":true});
    let initial =
        tomoai_core::dxf_component_draft::run_draft_request(&serde_json::to_vec(&req).unwrap())
            .unwrap();
    assert_eq!(initial["native_geometry_written"], true);
    let rows = initial["accepted_component_candidates"].as_array().unwrap();
    assert_eq!(
        rows.len(),
        3,
        "actual source candidates at {}",
        root.display()
    );
    let door = rows.iter().find(|r| r["class"] == "door").unwrap();
    assert_eq!(
        door["actual_opening_footprint_basis"],
        "actual_source_wall_jamb_pair"
    );
    let stage = |d: &Path| {
        let receipt = d.join("component-draft.json");
        let cp = d.join("native/document/master.checkpoint.json");
        json!({"component_draft_path":receipt,"component_draft_sha256":hash(&receipt),"checkpoint_path":cp,"checkpoint_sha256":hash(&cp)})
    };
    let prior_dir = root.join("prior");
    let p=tomoai_core::dxf_progressive_append::run_append_request(&serde_json::to_vec(&json!({"schema":"tomoai.dxf-progressive-component-draft-request/1","native":native,"native_sha256":native_sha,"out":prior_dir,"stages":[stage(&d)]})).unwrap()).unwrap();
    assert_eq!(p["logical_component_count"], 3);
    let prior = prior_dir.join("progressive-component-draft.json");
    let h = root.join("host");
    let result=tomoai_core::dxf_source_wall_hosts::run_wall_request(&serde_json::to_vec(&json!({"schema":"tomoai.dxf-source-wall-hosts-request/1","native":native,"native_sha256":native_sha,"out":h,"prior_receipt":prior,"prior_receipt_sha256":hash(&prior)})).unwrap()).unwrap();
    assert_eq!(result["native_geometry_written"], true);
    assert_eq!(
        result["accepted_opening_bindings"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        result["wall_replacement_lineage"].as_array().unwrap().len(),
        2
    );
    assert_eq!(
        result["accepted_component_candidates"][0]["native_part_count"],
        1
    );
    let final_dir = root.join("successor");
    let next=tomoai_core::dxf_progressive_append::run_append_request(&serde_json::to_vec(&json!({"schema":"tomoai.dxf-progressive-component-draft-request/1","native":native,"native_sha256":native_sha,"out":final_dir,"prior":{"receipt_path":prior,"receipt_sha256":hash(&prior)},"stages":[stage(&h)]})).unwrap()).unwrap();
    assert_eq!(next["logical_component_count"], 2);
    assert_eq!(next["actual_native_occurrence_count"], 2);
    assert_eq!(next["retired_components"].as_array().unwrap().len(), 2);
    assert_eq!(
        next["correction_proofs"][0]["actual_prior_nonselected_geometry_verified"],
        true
    );
    assert_eq!(hash(&source), sha);
    // A separate authored plan at a second nominal level has the same
    // source wall/aperture geometry. Its independent correction must not
    // recycle an earlier native BodyId.
    let first_head = final_dir.join("progressive-component-draft.json");
    let first_pin = hash(&first_head);
    let second_source = root.join("second-plan.dxf");
    fs::write(
        &second_source,
        drawing().replace("FIRST FLOOR PLAN", "SECOND FLOOR PLAN"),
    )
    .unwrap();
    let second_sha = hash(&second_source);
    let second_prepared = tomoai_core::dxf_prepared_pages::prepare_local_dxf_source_pages(
        &second_source,
        &second_sha,
        &native,
        &native_sha,
        Some("mm"),
        &root.join("second-cache"),
    )
    .unwrap();
    let second_inventory_dir = root.join("second-inventory");
    let second_inventory_request = json!({"schema":"tomoai.dxf-semantic-inventory-request/1","source_id":"architecture-second","drawing":second_source,"source_sha256":second_sha,"native":native,"native_sha256":native_sha,"out":second_inventory_dir,"unit_assumption":"mm","prepared_pages":second_prepared["prepared"],"build_topology":false,"retain_all_actual_segments":false,"sheet_anchor_hints":{"source_origin_xy_m":[0,0],"x_axis_labels":["1","3"],"y_axis_labels":["A","C"],"x_axis_span_m":8,"y_axis_span_m":10}});
    tomoai_core::dxf_semantic_inventory::run_inventory_request(
        &serde_json::to_vec(&second_inventory_request).unwrap(),
    )
    .unwrap();
    let second_inventory = second_inventory_dir.join("semantic-inventory.json");
    let second_src = json!({"source_id":"architecture-second","drawing":second_source,"source_sha256":second_sha,"inventory":second_inventory,"inventory_sha256":hash(&second_inventory),"unit_assumption":"mm"});
    let second_reg_dir = root.join("second-registration");
    let second_reg_request = json!({"schema":"tomoai.dxf-sheet-registration-request/1","native":native,"native_sha256":native_sha,"out":second_reg_dir,"reference_source_id":"architecture-second","sources":[second_src],"axis_match_tolerance_mm":1});
    let second_reg = tomoai_core::dxf_sheet_registration::run_registration_request(
        &serde_json::to_vec(&second_reg_request).unwrap(),
    )
    .unwrap();
    assert_eq!(second_reg["unique_nominal_mapping_count"], 1);
    let second_scope = &second_reg["source_sheet_comparisons"][0]["sheet_grid_candidate_id"];
    let second_reg_path = second_reg_dir.join("sheet-registration.json");
    let second = root.join("second");
    let mut second_request = req.clone();
    second_request["out"] = json!(second);
    second_request["native_append_stage"] = json!(true);
    second_request["scoped_registration"] = json!({"registration":second_reg_path,"registration_sha256":hash(&second_reg_path),"inventories":[second_src],"selections":[{"source_id":"architecture-second","sheet_grid_candidate_id":second_scope,"owner_nominal_level_m":3,"allowed_classes":["wall","door"]}]});
    let second_draft = tomoai_core::dxf_component_draft::run_draft_request(
        &serde_json::to_vec(&second_request).unwrap(),
    )
    .unwrap();
    assert_eq!(second_draft["native_geometry_written"], true);
    let two = root.join("two");
    let combined=tomoai_core::dxf_progressive_append::run_append_request(&serde_json::to_vec(&json!({"schema":"tomoai.dxf-progressive-component-draft-request/1","native":native,"native_sha256":native_sha,"out":two,"prior":{"receipt_path":first_head,"receipt_sha256":first_pin},"stages":[stage(&second)]})).unwrap()).unwrap();
    assert_eq!(combined["logical_component_count"], 5);
    let two_prior = two.join("progressive-component-draft.json");
    let two_pin = hash(&two_prior);
    let second_host = root.join("second-host");
    let hosts=tomoai_core::dxf_source_wall_hosts::run_wall_request(&serde_json::to_vec(&json!({"schema":"tomoai.dxf-source-wall-hosts-request/1","native":native,"native_sha256":native_sha,"out":second_host,"prior_receipt":two_prior,"prior_receipt_sha256":two_pin})).unwrap()).unwrap();
    assert_eq!(
        hosts["accepted_opening_bindings"].as_array().unwrap().len(),
        1
    );
    let last_dir = root.join("two-hosted");
    let last=tomoai_core::dxf_progressive_append::run_append_request(&serde_json::to_vec(&json!({"schema":"tomoai.dxf-progressive-component-draft-request/1","native":native,"native_sha256":native_sha,"out":last_dir,"prior":{"receipt_path":two_prior,"receipt_sha256":two_pin},"stages":[stage(&second_host)]})).unwrap()).unwrap();
    assert_eq!(last["logical_component_count"], 4);
    assert_eq!(last["actual_native_occurrence_count"], 4);
    assert_eq!(last["correction_proofs"].as_array().unwrap().len(), 2);
    assert_eq!(hash(&first_head), first_pin);
    assert_eq!(hash(&two_prior), two_pin);
    assert_eq!(hash(&second_source), second_sha);
    assert_eq!(hash(&source), sha);
    let _: Value = next;
    println!("actual generic source wall host proof {}", root.display());
}

// A real generic source drawing with one continuous shared pier on the first
// row and a second source pier split by a separate receiving column.  Both
// openings in the second row consume different actual cells of one old root;
// the side strips around the column must remain exactly once.
fn shared_windows_drawing() -> String {
    let mut s = drawing()
        .replace("A-DOOR", "A-WINDOW")
        .replace("DOOR_A", "WINDOW_A")
        .replace("\nDOOR\n", "\nWINDOW\n")
        .replace("\nD1\n", "\nW1\n")
        .replace("900x2100", "900x1200")
        .replace("2\nLAYER\n70\n5\n", "2\nLAYER\n70\n6\n")
        .replace(
            "0\nENDTAB",
            "0\nLAYER\n2\nA-COLUMN\n70\n0\n62\n7\n6\nCONTINUOUS\n0\nENDTAB",
        );
    let end = s.rfind("0\nENDSEC\n0\nEOF").unwrap();
    let mut extra = String::new();
    let mut id = 1000;
    rect(&mut extra, &mut id, "A-WALL", [5400, 1000], [7200, 1200]);
    for (x, y) in [(4500, 1000), (1800, 5000), (4500, 5000)] {
        extra.push_str(&format!("0\nINSERT\n5\n{id:X}\n8\nA-WINDOW\n2\nWINDOW_A\n10\n{x}\n20\n{y}\n30\n0\n41\n1\n42\n1\n43\n1\n50\n0\n"));
        id += 1;
    }
    for (a, b) in [
        ([500, 5000], [1800, 5200]),
        ([2700, 5000], [4500, 5200]),
        ([5400, 5000], [7200, 5200]),
    ] {
        rect(&mut extra, &mut id, "A-WALL", a, b);
    }
    rect(&mut extra, &mut id, "A-COLUMN", [3400, 5040], [3700, 5160]);
    s.insert_str(end, &extra);
    s
}

#[test]
#[ignore = "actual generic shared-pier source/native aperture and exact wall lineage"]
fn actual_generic_shared_source_window_piers() {
    let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
    let native_sha = hash(&native);
    let root = std::env::temp_dir().join(format!(
        "tomoai-generic-wall-host-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let source = root.join("wall.dxf");
    fs::write(&source, shared_windows_drawing()).unwrap();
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
    let reg_dir = root.join("registration");
    let r = json!({"schema":"tomoai.dxf-sheet-registration-request/1","native":native,"native_sha256":native_sha,"out":reg_dir,"reference_source_id":"architecture","sources":[src],"axis_match_tolerance_mm":1});
    let reg = tomoai_core::dxf_sheet_registration::run_registration_request(
        &serde_json::to_vec(&r).unwrap(),
    )
    .unwrap();
    assert_eq!(reg["unique_nominal_mapping_count"], 1);
    let scope = &reg["source_sheet_comparisons"][0]["sheet_grid_candidate_id"];
    let reg_path = reg_dir.join("sheet-registration.json");
    let d = root.join("initial");
    let req = json!({"schema":"tomoai.dxf-component-draft-request/1","native":native,"native_sha256":native_sha,"out":d,"sources":[],"scoped_registration":{"registration":reg_path,"registration_sha256":hash(&reg_path),"inventories":[src],"selections":[{"source_id":"architecture","sheet_grid_candidate_id":scope,"owner_nominal_level_m":0,"allowed_classes":["wall","window","column"]}]},"vertical_rules":{"wall":{"base_offset_mm":0,"height_mm":3000},"column":{"base_offset_mm":0,"height_mm":3000}},"adjustable_window_sill_concept_mm":800,"adjustable_window_sill_actual_jamb_only":true,"allow_isolated_draft":true,"nominal_quantization_max_residual_mm":0.5,"join_overlapping_material":true});
    let initial =
        tomoai_core::dxf_component_draft::run_draft_request(&serde_json::to_vec(&req).unwrap())
            .unwrap();
    assert_eq!(initial["native_geometry_written"], true);
    let rows = initial["accepted_component_candidates"].as_array().unwrap();
    assert_eq!(
        rows.iter()
            .filter(|r| r["class"] == "window"
                && r["actual_opening_footprint_basis"] == "actual_source_wall_jamb_pair")
            .count(),
        4,
        "{}",
        root.display()
    );
    assert!(
        rows.iter().any(|r| r["class"] == "wall"
            && r["actual_material_boxes_mm"]
                .as_array()
                .is_some_and(|a| a.len() > 2)),
        "source actual wall root partition {}",
        root.display()
    );
    let stage = |d: &Path| {
        let receipt = d.join("component-draft.json");
        let cp = d.join("native/document/master.checkpoint.json");
        json!({"component_draft_path":receipt,"component_draft_sha256":hash(&receipt),"checkpoint_path":cp,"checkpoint_sha256":hash(&cp)})
    };
    let prior_dir = root.join("prior");
    let _p=tomoai_core::dxf_progressive_append::run_append_request(&serde_json::to_vec(&json!({"schema":"tomoai.dxf-progressive-component-draft-request/1","native":native,"native_sha256":native_sha,"out":prior_dir,"stages":[stage(&d)]})).unwrap()).unwrap();
    let prior = prior_dir.join("progressive-component-draft.json");
    let p_pin = hash(&prior);
    let h = root.join("host");
    let result=tomoai_core::dxf_source_wall_hosts::run_wall_request(&serde_json::to_vec(&json!({"schema":"tomoai.dxf-source-wall-hosts-request/1","native":native,"native_sha256":native_sha,"out":h,"prior_receipt":prior,"prior_receipt_sha256":p_pin})).unwrap()).unwrap();
    assert_eq!(result["native_geometry_written"], true);
    let bindings = result["accepted_opening_bindings"].as_array().unwrap();
    assert_eq!(bindings.len(), 4);
    let mut counts = std::collections::BTreeMap::new();
    let mut ids = std::collections::BTreeSet::new();
    let mut fills = std::collections::BTreeSet::new();
    for b in bindings {
        assert_eq!(b["native_host_binding_verified"], true);
        assert!(ids.insert(b["opening_id"].as_str().unwrap()));
        assert!(fills.insert(b["filling_component_id"].as_str().unwrap()));
        *counts
            .entry(b["host_component_id"].as_str().unwrap())
            .or_insert(0) += 1;
    }
    assert_eq!(counts.len(), 3);
    assert_eq!(counts.values().filter(|&&n| n == 2).count(), 1);
    let lineage = result["wall_replacement_lineage"].as_array().unwrap();
    let mut roots = std::collections::BTreeSet::new();
    assert!(lineage
        .iter()
        .all(|r| roots.insert(r["old_component_id"].as_str().unwrap())));
    let split = lineage
        .iter()
        .find(|r| {
            r["new_host_component_ids"]
                .as_array()
                .is_some_and(|a| a.len() == 2)
        })
        .expect("one source root split across two host groups");
    assert_eq!(split["host_original_cells"].as_array().unwrap().len(), 2);
    assert_eq!(split["retained_remainders"].as_array().unwrap().len(), 2);
    let volume = |b: &Value| {
        (0..3)
            .map(|k| b[1][k].as_i64().unwrap() as i128 - b[0][k].as_i64().unwrap() as i128)
            .product::<i128>()
    };
    let original_volume = rows
        .iter()
        .filter(|r| roots.contains(r["component_id"].as_str().unwrap()))
        .flat_map(|r| r["actual_material_boxes_mm"].as_array().unwrap())
        .map(volume)
        .sum::<i128>();
    let new_material: Value =
        serde_json::from_slice(&fs::read(h.join("source-wall-lineage.json")).unwrap()).unwrap();
    let added_volume = new_material["new_material_cells"]
        .as_array()
        .unwrap()
        .iter()
        .map(volume)
        .sum::<i128>();
    let replacement_volume = result["accepted_component_candidates"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|r| r["actual_material_boxes_mm"].as_array().unwrap())
        .map(volume)
        .sum::<i128>();
    assert_eq!(original_volume + added_volume, replacement_volume);
    assert_eq!(
        result["native_result"]["straight_wall_opening_family_proof"]["logical_wall_count"],
        3
    );
    let next=tomoai_core::dxf_progressive_append::run_append_request(&serde_json::to_vec(&json!({"schema":"tomoai.dxf-progressive-component-draft-request/1","native":native,"native_sha256":native_sha,"out":root.join("successor"),"prior":{"receipt_path":prior,"receipt_sha256":p_pin},"stages":[stage(&h)]})).unwrap()).unwrap();
    assert_eq!(
        next["retired_components"].as_array().unwrap().len(),
        lineage.len()
    );
    assert_eq!(
        next["correction_proofs"][0]["actual_prior_nonselected_geometry_verified"],
        true
    );
    assert_eq!(hash(&prior), p_pin);
    assert_eq!(hash(&source), sha);
    println!("actual shared-source wall host proof {}", root.display());
}
