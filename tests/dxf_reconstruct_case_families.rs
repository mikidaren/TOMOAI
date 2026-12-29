//! Generic independently authored two-source owner case plus explicit source
//! family confirmation through the actual local host MCP and native append.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
fn hash(p: &Path) -> String {
    Sha256::digest(fs::read(p).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn source(architecture: bool) -> Vec<u8> {
    let mut d=String::from("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n5\n");
    for l in ["GRID", "G-SHET-NAME", "COLU", "LEVEL", "RAILING"] {
        d.push_str(&format!("0\nLAYER\n2\n{l}\n70\n0\n62\n7\n6\nCONTINUOUS\n"))
    }
    d.push_str("0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    let mut id = 0x100;
    let map = |p: [i64; 2]| {
        if architecture {
            p
        } else {
            [-p[1] + 26000, p[0] + 17000]
        }
    };
    let line = |d: &mut String, id: &mut u32, l: &str, a: [i64; 2], b: [i64; 2]| {
        let a = map(a);
        let b = map(b);
        d.push_str(&format!(
            "0\nLINE\n5\n{:X}\n8\n{l}\n10\n{}\n20\n{}\n30\n0\n11\n{}\n21\n{}\n31\n0\n",
            *id, a[0], a[1], b[0], b[1]
        ));
        *id += 1;
    };
    let text = |d: &mut String, id: &mut u32, l: &str, a: [i64; 2], t: &str, mapped: bool| {
        let a = if mapped { map(a) } else { a };
        d.push_str(&format!(
            "0\nTEXT\n5\n{:X}\n8\n{l}\n10\n{}\n20\n{}\n30\n0\n40\n150\n1\n{t}\n",
            *id, a[0], a[1]
        ));
        *id += 1;
    };
    for (x, t) in [(0, "1"), (3800, "2"), (9000, "3")] {
        line(&mut d, &mut id, "GRID", [x, -800], [x, 9300]);
        text(&mut d, &mut id, "GRID", [x, -1100], t, true);
    }
    for (y, t) in [(0, "A"), (3400, "B"), (8500, "C")] {
        line(&mut d, &mut id, "GRID", [-800, y], [9800, y]);
        text(&mut d, &mut id, "GRID", [-1100, y], t, true);
    }
    text(
        &mut d,
        &mut id,
        "G-SHET-NAME",
        [3800, -1800],
        if architecture {
            "FIRST FLOOR PLAN"
        } else {
            "FIRST FLOOR COLUMN PLAN"
        },
        true,
    );
    if architecture {
        // One actual two-segment guard centerline inside the registered source plan.
        line(&mut d, &mut id, "RAILING", [4400, 6500], [7600, 6500]);
        line(&mut d, &mut id, "RAILING", [7600, 6500], [7600, 8100]);
    } else {
        for (lo, hi) in [([100, 200], [550, 650]), ([2200, 900], [2700, 1350])] {
            d.push_str(&format!(
                "0\nLWPOLYLINE\n5\n{id:X}\n8\nCOLU\n90\n4\n70\n1\n"
            ));
            id += 1;
            for p in [lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]] {
                let p = map(p);
                d.push_str(&format!("10\n{}\n20\n{}\n", p[0], p[1]));
            }
        }
        for (raw, x, y) in [
            ("Structural level schedule", 43000, -1500),
            ("Main storey number", 42000, 0),
            ("Elevation (m)", 44000, 0),
            ("Structural datum", 44000, 400),
            ("Storey height (m)", 46000, 0),
            ("-0.10", 43500, 1000),
            ("1", 42000, 1500),
            ("3.0", 45500, 1500),
            ("2.90", 43500, 2000),
            ("2", 42000, 2500),
            ("2.9", 45500, 2500),
            ("5.80", 43500, 3000),
        ] {
            text(&mut d, &mut id, "LEVEL", [x, y], raw, false);
        }
    }
    d.push_str("0\nENDSEC\n0\nEOF\n");
    d.into_bytes()
}
fn run(req: &Value) -> Value {
    let mut c = Command::new(env!("CARGO_BIN_EXE_tomoai"))
        .arg("dxf-reconstruct-case")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(req).unwrap())
        .unwrap();
    let r = c.wait_with_output().unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stdout));
    serde_json::from_slice(&r.stdout).unwrap()
}
#[test]
#[ignore = "actual pinned native source/exchange carrier and local registered family MCP"]
fn actual_source_family_owner_confirmation_and_append() {
    let root = PathBuf::from(std::env::var_os("TOMOAI_RECONSTRUCT_FAMILY_OUT").unwrap());
    let retained = root.join("pipeline/request.json").exists();
    let case = root.join("owner-case");
    if !retained {
        fs::create_dir(&root).unwrap();

        fs::create_dir_all(case.join("input")).unwrap();
        for (file, architecture) in [("architecture.dxf", true), ("structure.dxf", false)] {
            fs::write(case.join("input").join(file), source(architecture)).unwrap();
        }
        fs::write(case.join("instruction.md"),"Drawing units: mm. Architectural DXF origin: (0, 0) mm. Positive X from axis 1 to axis 3, spacing 9 m. Positive Y from axis A to axis C, spacing 8.5 m.\nFirst floor plan. Ground finished floor elevation: 0 m.").unwrap();
    }
    let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
    let export = PathBuf::from(std::env::var_os("TOMOAI_IFC_NATIVE").unwrap());
    let mut req = json!({"schema":"tomoai.dxf-reconstruct-case-request/1","case_root":case,"out":root.join("pipeline"),"native":native,"native_sha256":hash(&native),"export_native":export,"export_native_sha256":hash(&export),"axis_match_tolerance_mm":1,"allow_isolated_draft":true,"review_source_families":true});
    let reviewed = if retained {
        serde_json::from_slice(&fs::read(root.join("reviewed.json")).unwrap()).unwrap()
    } else {
        let value = run(&req);
        fs::write(
            root.join("reviewed.json"),
            serde_json::to_vec_pretty(&value).unwrap(),
        )
        .unwrap();
        value
    };
    assert_eq!(
        reviewed["state"], "case_paused_at_completed_stage",
        "{reviewed}"
    );
    let before = reviewed["native_head"].clone();
    assert_eq!(before["logical_component_count"], 2);
    let catalog_p = root.join("pipeline/family-review/catalog.json");
    let catalog: Value = serde_json::from_slice(&fs::read(&catalog_p).unwrap()).unwrap();
    let options = catalog["scopes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| {
            s["source_id"] == "architectural"
                && s["nominal_registration_state"] == "actual_nominal_mapping"
        })
        .flat_map(|s| {
            s["railing_candidates"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|r| r["point_count"].as_u64().unwrap_or(0) > 2)
                .map(move |r| (s, r))
        })
        .collect::<Vec<_>>();
    let [(scope, candidate)] = options.as_slice() else {
        panic!("expected one actual source guard path: {catalog}")
    };
    // Explicit owner-adjustable parameters, actual horizontal coordinates from
    // the catalog/source registration, never from the authored test coordinates.
    req["family_decision"] = json!({"catalog_sha256":hash(&catalog_p),"isolated_draft_approved":true,"tool_arguments":{"operation":"prepare","recipe_base":{"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":"owner-family-generic","evidence":{"kind":"explicit_concept"},"materials":[{"key":"steel","rgb":[110,110,110]}],"prototypes":[],"instances":[]},"selections":[{"kind":"railing","source_id":scope["source_id"],"scope_id":scope["scope_id"],"candidate_id":candidate["candidate_id"],"basis_note":"Owner explicitly accepts adjustable guard centerline and nominal ground datum; height and members are proposed, not measured.","controls":{"key":"guard","group":"level_0","source_path_interpreted_as_centerline":true,"registered_origin_mm":[0,0,0],"base_mm":0,"height_mm":1100,"max_post_spacing_mm":1200,"post_size_mm":60,"handrail_width_mm":70,"handrail_height_mm":45,"post_material":"steel","handrail_material":"steel","edge_role":"other_edge","infill":{"kind":"none"}}}]}});
    if retained {
        req["retry_failed_family_receipt"] = json!(true);
        if fs::read_dir(root.join("pipeline"))
            .unwrap()
            .flatten()
            .any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("ifc-successor-")
                    && e.path().extension().is_some_and(|x| x == "json")
            })
        {
            req["retry_family_exchange_profile"] = json!(true);
        }
    }
    let final_result = run(&req);
    fs::write(
        root.join(if retained {
            "profile-recovered-final.json"
        } else {
            "final.json"
        }),
        serde_json::to_vec_pretty(&final_result).unwrap(),
    )
    .unwrap();
    assert_eq!(
        final_result["state"], "source_bound_partial_ifc_ready",
        "{final_result}"
    );
    assert_eq!(final_result["native_head"]["logical_component_count"], 3);
    assert!(
        final_result["native_head"]["native_occurrence_count"]
            .as_u64()
            .unwrap()
            > 3
    );
    assert_eq!(
        hash(Path::new(before["checkpoint_path"].as_str().unwrap())),
        before["checkpoint_sha256"].as_str().unwrap()
    );
    assert_eq!(final_result["ifc"]["receipt"]["actual_ifc_exported"], true);
    let replay = run(&req);
    assert_eq!(replay["native_head"], final_result["native_head"]);
    assert_eq!(replay["ifc"], final_result["ifc"]);
    assert_eq!(
        replay["reused_stage_count"],
        final_result["stages"].as_array().unwrap().len()
    );
    for (file, a) in [("architecture.dxf", true), ("structure.dxf", false)] {
        assert_eq!(fs::read(case.join("input").join(file)).unwrap(), source(a));
    }
}
