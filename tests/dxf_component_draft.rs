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
