//! Actual source-derived isolated native components across two nominally registered DXF files.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf};
fn hash(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn dxf(
    unit: u32,
    layers: &[&str],
    point: impl Fn([f64; 2]) -> [f64; 2],
    profiles: &[(&str, [[f64; 2]; 2])],
    wall_band: bool,
) -> Vec<u8> {
    let mut s=format!("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n{unit}\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n{}\n",layers.len());
    for layer in layers {
        s.push_str(&format!(
            "0\nLAYER\n2\n{layer}\n70\n0\n62\n7\n6\nCONTINUOUS\n"
        ));
    }
    s.push_str("0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    let mut id = 100;
    for (a, b) in [0., 3., 7.]
        .into_iter()
        .map(|x| ([x, -1.], [x, 11.]))
        .chain([0., 4., 10.].into_iter().map(|y| ([-1., y], [8., y])))
    {
        let a = point(a);
        let b = point(b);
        s.push_str(&format!(
            "0\nLINE\n5\n{id:X}\n8\nGRID\n10\n{}\n20\n{}\n30\n0\n11\n{}\n21\n{}\n31\n0\n",
            a[0], a[1], b[0], b[1]
        ));
        id += 1;
    }
    for (layer, [lo, hi]) in profiles {
        s.push_str(&format!(
            "0\nLWPOLYLINE\n5\n{id:X}\n8\n{layer}\n90\n4\n70\n1\n"
        ));
        id += 1;
        for p in [*lo, [hi[0], lo[1]], *hi, [lo[0], hi[1]]] {
            let p = point(p);
            s.push_str(&format!("10\n{}\n20\n{}\n", p[0], p[1]));
        }
    }
    if wall_band {
        for y in [0., 0.2] {
            let a = point([0., y]);
            let b = point([3., y]);
            s.push_str(&format!(
                "0\nLINE\n5\n{id:X}\n8\nA-WALL\n10\n{}\n20\n{}\n30\n0\n11\n{}\n21\n{}\n31\n0\n",
                a[0], a[1], b[0], b[1]
            ));
            id += 1;
        }
    }
    s.push_str("0\nENDSEC\n0\nEOF\n");
    s.into_bytes()
}

#[test]
#[ignore = "actual pinned native source carrier and isolated native layout; no provider"]
fn actual_cross_file_source_component_draft() {
    let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
    let root = std::env::temp_dir().join(format!(
        "tomoai-dxf-source-draft-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let a = dxf(
        4,
        &[
            "GRID",
            "A-WALL",
            "A-DOOR",
            "A-WINDOW",
            "A-STAIR",
            "A-CURTAINWALL",
            "A-RAILING",
        ],
        |p| p.map(|x| x * 1000.),
        &[
            ("A-DOOR", [[1., 0.], [1.9, 0.2]]),
            ("A-WINDOW", [[2., 0.], [2.6, 0.2]]),
            ("A-STAIR", [[0., 2.], [2., 3.]]),
            ("A-CURTAINWALL", [[6., 2.], [6.1, 4.]]),
            ("A-RAILING", [[0., 9.], [3., 9.05]]),
        ],
        true,
    );
    let b = dxf(
        6,
        &[
            "GRID",
            "S-SLAB",
            "S-FOOTING",
            "S-COLUMN",
            "S-BEAM",
            "A-ROOF",
        ],
        |p| [-p[1] + 14., p[0] + 5.],
        &[
            ("S-SLAB", [[0., 0.], [7., 10.]]),
            ("S-FOOTING", [[0., 0.], [7., 10.]]),
            ("S-COLUMN", [[4., 1.], [4.4, 1.4]]),
            ("S-BEAM", [[4., 1.], [6., 1.4]]),
            ("A-ROOF", [[0., 0.], [7., 10.]]),
        ],
        false,
    );
    let path_a = root.join("architectural.dxf");
    let path_b = root.join("structural.dxf");
    fs::write(&path_a, &a).unwrap();
    fs::write(&path_b, &b).unwrap();
    let req = json!({"schema":"tomoai.dxf-component-draft-request/1","native":native,"native_sha256":hash(&fs::read(&native).unwrap()),"out":root.join("draft"),
        "sources":[{"id":"architectural","path":path_a,"sha256":hash(&a),"role":"architectural","layer_selection":["GRID"],"owner_nominal_level_m":0.},
            {"id":"structural","path":path_b,"sha256":hash(&b),"role":"structural","layer_selection":["GRID"],"owner_nominal_level_m":0.}],
        "vertical_rules":{"wall":{"base_offset_mm":0,"height_mm":3000},"column":{"base_offset_mm":0,"height_mm":2700},
            "beam":{"base_offset_mm":2700,"height_mm":300},"slab":{"base_offset_mm":-200,"height_mm":200},
            "foundation":{"base_offset_mm":-500,"height_mm":300},"roof":{"base_offset_mm":3000,"height_mm":200}},
        "allow_nominal_band_end_closure":true,"allow_isolated_draft":true});
    println!("source-derived native proof root: {}", root.display());
    let result =
        tomoai_core::dxf_component_draft::run_draft_request(&serde_json::to_vec(&req).unwrap())
            .unwrap();
    assert_eq!(result["native_geometry_written"], true, "{result}");
    let accepted = result["accepted_component_candidates"].as_array().unwrap();
    assert_eq!(
        accepted.len(),
        6,
        "{}",
        result["unresolved_component_candidates"]
    );
    assert_eq!(
        result["native_result"]["actual_occurrence_bounds_checked"],
        6
    );
    let expected = json!({"wall":[[0,0,0],[3000,200,3000]],"column":[[4000,1000,0],[4400,1400,2700]],
        "beam":[[4000,1000,2700],[6000,1400,3000]],"slab":[[0,0,-200],[7000,10000,0]],
        "foundation":[[0,0,-500],[7000,10000,-200]],"roof":[[0,0,3000],[7000,10000,3200]]});
    for c in accepted {
        assert_eq!(
            c["nominal_world_bounds_mm"],
            expected[c["class"].as_str().unwrap()]
        );
        assert_eq!(c["native_binding_verified"], true);
        assert_eq!(c["native_occurrences"].as_array().unwrap().len(), 1);
        assert_ne!(c["native_occurrences"][0]["object_id"], Value::Null);
    }
    let unresolved = result["unresolved_component_candidates"]
        .as_array()
        .unwrap();
    assert_eq!(unresolved.len(), 5);
    assert_eq!(result["measurement_verified"], false);
    assert_eq!(fs::read(path_a).unwrap(), a);
    assert_eq!(fs::read(path_b).unwrap(), b);
}

#[test]
#[ignore = "actual local native source carrier and explicit owner review; no provider"]
fn actual_source_replacement_owner_confirmation_and_undo() {
    let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
    let native_sha = hash(&fs::read(&native).unwrap());
    let root = std::env::temp_dir().join(format!(
        "tomoai-source-replacement-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let raw = |v: &Value| serde_json::to_vec(v).unwrap();
    let draft = |name: &str, profiles: &[(&str, [[f64; 2]; 2])]| {
        let dir = root.join(name);
        fs::create_dir(&dir).unwrap();
        let a = dxf(4, &["GRID"], |p| p.map(|x| x * 1000.), &[], false);
        let b = dxf(
            6,
            &["GRID", "S-COLUMN"],
            |p| [-p[1] + 14., p[0] + 5.],
            profiles,
            false,
        );
        let pa = dir.join("a.dxf");
        let pb = dir.join("b.dxf");
        fs::write(&pa, &a).unwrap();
        fs::write(&pb, &b).unwrap();
        let out = dir.join("draft");
        let d=tomoai_core::dxf_component_draft::run_draft_request(&raw(&json!({"schema":"tomoai.dxf-component-draft-request/1","native":native,"native_sha256":native_sha,"out":out,
            "sources":[{"id":"architectural","path":pa,"sha256":hash(&a),"role":"architectural","layer_selection":["GRID"],"owner_nominal_level_m":0.},{"id":"structural","path":pb,"sha256":hash(&b),"role":"structural","layer_selection":["GRID"],"owner_nominal_level_m":0.}],
            "vertical_rules":{"column":{"base_offset_mm":0,"height_mm":3000}},"allow_isolated_draft":true,"native_append_stage":name.starts_with("alternate")}))).unwrap();
        assert_eq!(d["native_geometry_written"], true, "{d}");
        let receipt = out.join("component-draft.json");
        let cp = out.join("native/document/master.checkpoint.json");
        let stage = json!({"component_draft_path":receipt,"component_draft_sha256":hash(&fs::read(&receipt).unwrap()),"checkpoint_path":cp,"checkpoint_sha256":hash(&fs::read(&cp).unwrap())});
        (d, stage)
    };
    let (old, old_stage) = draft(
        "old",
        &[
            ("S-COLUMN", [[1., 1.], [1.6, 1.6]]),
            ("S-COLUMN", [[4., 4.], [4.6, 4.6]]),
        ],
    );
    let (new, new_stage) = draft("alternate", &[("S-COLUMN", [[1.1, 1.1], [1.5, 1.5]])]);
    let (other, other_stage) = draft("alternate-other", &[("S-COLUMN", [[4.1, 4.1], [4.5, 4.5]])]);
    let other_cp = PathBuf::from(other_stage["checkpoint_path"].as_str().unwrap());
    let other_receipt = PathBuf::from(other_stage["component_draft_path"].as_str().unwrap());
    let other_before = fs::read(&other_cp).unwrap();
    let other_receipt_before = fs::read(&other_receipt).unwrap();
    let old_rows = old["accepted_component_candidates"].as_array().unwrap();
    assert_eq!(old_rows.len(), 2);
    let selected = old_rows
        .iter()
        .find(|r| r["nominal_world_bounds_mm"][0][0] == 1000)
        .unwrap();
    let retained = old_rows
        .iter()
        .find(|r| r["component_id"] != selected["component_id"])
        .unwrap();
    let replacement = &new["accepted_component_candidates"][0];
    let prior_dir = root.join("prior");
    let prior=tomoai_core::dxf_progressive_append::run_append_request(&raw(&json!({"schema":"tomoai.dxf-progressive-component-draft-request/1","native":native,"native_sha256":native_sha,"out":prior_dir,"stages":[old_stage]}))).unwrap();
    let prior_path = prior_dir.join("progressive-component-draft.json");
    let old_cp = PathBuf::from(prior["native_checkpoint_path"].as_str().unwrap());
    let before = fs::read(&old_cp).unwrap();
    let review_dir = root.join("review");
    let proposal=tomoai_core::dxf_progressive_append::run_replacement_prepare(&raw(&json!({"schema":"tomoai.source-replacement-prepare-request/1","out":review_dir,"selection":{"prior":{"receipt_path":prior_path,"receipt_sha256":hash(&fs::read(&prior_path).unwrap())},"replacement":new_stage,"old_component_id":selected["component_id"],"replacement_component_id":replacement["component_id"],"reason":"Independent source section outline disagrees with prior outline."}}))).unwrap();
    assert_eq!(proposal["state"], "awaiting_explicit_owner_confirmation");
    assert_eq!(fs::read(&old_cp).unwrap(), before);
    let review = review_dir.join("source-replacement-review.json");
    let out = root.join("confirmed");
    let mut request = json!({"schema":"tomoai.source-replacement-apply-request/1","proposal":review,"proposal_sha256":hash(&fs::read(&review).unwrap()),"current_checkpoint_sha256":prior["native_checkpoint_sha256"],"current_revision":prior["native_revision"],"old_component_id":selected["component_id"],"replacement_component_id":replacement["component_id"],"owner_confirmed":false,"native":native,"native_sha256":native_sha,"out":out});
    assert!(tomoai_core::dxf_progressive_append::run_replacement_apply(&raw(&request)).is_err());
    assert!(!out.exists());
    let catalog_dir = root.join("catalog");
    let catalog=tomoai_core::dxf_progressive_append::run_replacement_catalog_prepare(&raw(&json!({"schema":"tomoai.source-replacement-catalog-prepare-request/1","out":catalog_dir,"selections":[proposal["selection"],{"prior":proposal["selection"]["prior"],"replacement":other_stage,"old_component_id":retained["component_id"],"replacement_component_id":other["accepted_component_candidates"][0]["component_id"],"reason":"Second independent outline discrepancy."}]}))).unwrap();
    assert_eq!(catalog["candidate_count"], 2);
    let catalog_path = catalog_dir.join("source-replacement-catalog.json");
    let review_id = catalog["entries"][0]["review_id"].clone();
    request = json!({"schema":"tomoai.source-replacement-catalog-apply-request/1","catalog":catalog_path,"catalog_sha256":hash(&fs::read(&catalog_path).unwrap()),"selected_review_id":review_id,"current_checkpoint_sha256":prior["native_checkpoint_sha256"],"current_revision":prior["native_revision"],"owner_confirmed":false,"native":native,"native_sha256":native_sha,"out":out});
    assert!(
        tomoai_core::dxf_progressive_append::run_replacement_catalog_apply(&raw(&request)).is_err()
    );
    assert!(!out.exists());
    request["owner_confirmed"] = json!(true);
    request["current_revision"] = json!(prior["native_revision"].as_u64().unwrap() + 1);
    assert!(
        tomoai_core::dxf_progressive_append::run_replacement_catalog_apply(&raw(&request)).is_err()
    );
    assert!(!out.exists());
    request["current_revision"] = prior["native_revision"].clone();
    let applied =
        tomoai_core::dxf_progressive_append::run_replacement_catalog_apply(&raw(&request)).unwrap();
    assert_eq!(
        applied["retired_components"][0]["source_reclassification_evidence"]["source_review"]
            ["review_catalog_selection"]["selected_review_id"],
        review_id
    );
    assert_eq!(applied["stages"].as_array().unwrap().len(), 2);
    assert_eq!(fs::read(&other_cp).unwrap(), other_before);
    assert_eq!(fs::read(&other_receipt).unwrap(), other_receipt_before);
    assert_eq!(applied["logical_component_count"], 2);
    assert_eq!(
        applied["retired_components"][0]["component_id"],
        selected["component_id"]
    );
    assert_eq!(
        applied["retired_components"][0]["source_reclassification_evidence"]["basis"],
        "owner_confirmed_source_replacement"
    );
    assert_eq!(
        applied["native_revision"].as_u64().unwrap(),
        prior["native_revision"].as_u64().unwrap() + 2
    );
    let read_cp = |p: &PathBuf| serde_json::from_slice::<Value>(&fs::read(p).unwrap()).unwrap();
    let graph = |cp: &Value| {
        cp["edits"]
            .as_array()
            .unwrap()
            .iter()
            .rev()
            .find_map(|r| r.get("document").filter(|d| d.is_object()))
            .unwrap()
            .clone()
    };
    let start = read_cp(&old_cp);
    let mut head = PathBuf::from(applied["native_checkpoint_path"].as_str().unwrap());
    let after = read_cp(&head);
    let retained_root = &retained["native_occurrences"][0]["instance_path"][0];
    let retained_instance = |g: &Value| {
        g["instances"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == *retained_root)
            .unwrap()
            .clone()
    };
    assert_eq!(
        retained_instance(&graph(&start)),
        retained_instance(&graph(&after))
    );
    for i in 0..2 {
        let cp = read_cp(&head);
        let batch = root.join(format!("undo-{i}.json"));
        let undone = root.join(format!("undo-{i}.checkpoint.json"));
        fs::write(&batch,raw(&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":cp["revision"],"commands":[{"type":"undo"}]}))).unwrap();
        let o = std::process::Command::new(&native)
            .args(["kernel", "apply", "--commands"])
            .arg(&batch)
            .arg("--checkpoint-in")
            .arg(&head)
            .arg("--checkpoint-out")
            .arg(&undone)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        head = undone;
    }
    let undone = read_cp(&head);
    // Undo cursor, not the final append edit, owns the live document.
    let cursor = undone["cursor"].as_u64().unwrap() as usize;
    let restored = undone["edits"].as_array().unwrap()[..cursor]
        .iter()
        .rev()
        .find_map(|r| r.get("document").filter(|d| d.is_object()))
        .unwrap();
    assert_eq!(*restored, graph(&start));
    assert_eq!(fs::read(&old_cp).unwrap(), before);
    println!("actual owner source replacement proof {}", root.display());
}
