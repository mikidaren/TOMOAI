use super::*;
fn bodies() -> [AnalyticBody; 3] {
    [
        AnalyticBody {
            id: "unit-rect".into(),
            shape: AnalyticShape::RectPrism {
                origin_mm: [-2000, 0, 125],
                size_mm: [1000, 2000, 3000],
            },
        },
        AnalyticBody {
            id: "unit-disc".into(),
            shape: AnalyticShape::DiskPrism {
                center_mm: [2000, -1000],
                base_mm: 125,
                height_mm: 3000,
                radius_mm: 1000,
            },
        },
        AnalyticBody {
            id: "unit-ring".into(),
            shape: AnalyticShape::RingPrism {
                center_mm: [10000, 2000],
                base_mm: 250,
                height_mm: 4000,
                inner_radius_mm: 2000,
                outer_radius_mm: 3000,
            },
        },
    ]
}
#[test]
fn canonical_compiler_rejects_degenerate_ring_and_unproven_si_conversion() {
    let b = AnalyticBody {
        id: "bad-ring".into(),
        shape: AnalyticShape::RingPrism {
            center_mm: [0, 0],
            base_mm: 0,
            height_mm: 1000,
            inner_radius_mm: 2000,
            outer_radius_mm: 2000,
        },
    };
    assert!(authored_commands(&b).is_err());
    let b = AnalyticBody {
        id: "off-grid".into(),
        shape: AnalyticShape::DiskPrism {
            center_mm: [1, 0],
            base_mm: 0,
            height_mm: 1000,
            radius_mm: 1000,
        },
    };
    assert_eq!(
        authored_commands(&b).unwrap_err().code,
        ErrorCode::Unsupported
    );
}

#[test]
#[ignore = "requires explicit pinned native binary; no network or model calls"]
fn actual_native_cold_archive_and_negative_mutations() {
    let p = std::env::var_os("TOMOAI_ANALYTIC_NATIVE").expect("explicit native binary");
    let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").expect("explicit native pin");
    let out = std::env::temp_dir().join(format!(
        "tomoai-analytic-native-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let bodies = bodies();
    let r = run_analytic_native(&bodies, Path::new(&p), &pin, &out).unwrap();
    assert_eq!(r["native_revision"], 4);
    let rows = r["actual_solids"].as_array().unwrap();
    let ring = rows.iter().find(|r| r["id"] == "unit-ring").unwrap();
    assert_eq!(
        ring["volume_m3"],
        json!({"numerator":"20000000000","denominator":"1000000000","times_pi":true})
    );
    assert_eq!(ring["faces"], 6);
    let raw = fs::read(out.join("master.checkpoint.json")).unwrap();
    assert_eq!(
        verify_analytic_checkpoint(&raw, &bodies).unwrap(),
        rows.clone()
    );
    assert!(run_analytic_native(&bodies, Path::new(&p), &pin, &out).is_err());
    let cp: Value = serde_json::from_slice(&raw).unwrap();
    let a = cp["current"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|i| {
            let v: Value =
                serde_json::from_str(cp["snapshots"][i.as_u64()? as usize]["archive"].as_str()?)
                    .ok()?;
            (v["id"] == "unit-ring").then_some(v)
        })
        .unwrap();
    for i in 0..4 {
        let mut bad = a.clone();
        match i {
            0 => bad["faces"][0]["inner_loops"] = json!([]),
            1 => bad["faces"][2]["surface"]["profile"]["radius"] = json!(4.),
            2 => bad["coedges"][0]["twin"] = json!("missing"),
            _ => bad["placement"]["origin"]["x"] = json!(0.),
        }
        assert!(
            certify_analytic_body(&serde_json::to_vec(&bad).unwrap(), &bodies[2]).is_err(),
            "{i}"
        );
    }
    println!("actual output: {}", out.display());
}

#[test]
#[ignore = "requires explicit pinned native binary; no network or model calls"]
fn actual_native_analytic_graph_world_witness_and_tamper_refusals() {
    use crate::{
        component_layout_analytic::prepare_analytic_component_layout,
        reference_runner::run_document_assembly,
    };
    let binary = std::env::var_os("TOMOAI_ANALYTIC_NATIVE").expect("explicit native binary");
    let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").expect("explicit native pin");
    let root = std::env::temp_dir().join(format!(
        "tomoai-analytic-graph-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let part = |key: &str, role: &str, material: &str, shape: Value| {
        json!({
            "key":key,"role":role,"material":material,"basis":"explicit_concept_assumption",
            "photo_region_note":"generic analytic fixture; no survey claim","shape":shape,"repeats":[]
        })
    };
    let ring = json!({"kind":"ring_prism","center_mm":[0,0],"base_mm":250,"height_mm":3000,
        "inner_radius_mm":1500,"outer_radius_mm":2000});
    let post =
        json!({"kind":"disk_prism","center_mm":[0,0],"base_mm":0,"height_mm":2000,"radius_mm":500});
    let pier = json!({"kind":"rect_prism","origin_mm":[2500,-500,0],"size_mm":[1000,1000,1500]});
    let void = json!({"kind":"ring_prism","center_mm":[0,0],"base_mm":500,"height_mm":1250,
        "inner_radius_mm":750,"outer_radius_mm":1250});
    let args = json!({"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint",
        "units":"mm","building_key":"radial-fixture","evidence":{"kind":"explicit_concept"},
        "materials":[{"key":"clay","rgb":[160,90,70]},{"key":"stone","rgb":[170,170,180]}],
        "prototypes":[{"key":"radial","local_min_mm":[-2250,-2250,-125],"extent_mm":[6000,4500,3750],
            "parts":[part("ring","wall","clay",ring),part("post","core","stone",post),part("pier","pilotis","stone",pier)],
            "protected_voids":[void]}],
        "instances":[{"key":"west","prototype":"radial","group":"one-floor","origin_mm":[10000,-7500,500]},
                     {"key":"east","prototype":"radial","group":"one-floor","origin_mm":[18000,-7500,500]}]
    });
    let plan = prepare_analytic_component_layout(&serde_json::to_vec(&args).unwrap()).unwrap();
    let bodies: Vec<AnalyticBody> = serde_json::from_value(plan["native_bodies"].clone()).unwrap();
    let stage = root.join("stage");
    let graph = root.join("graph");
    let created = run_analytic_native(&bodies, Path::new(&binary), &pin, &stage).unwrap();
    let mut manifest = plan["document_manifest_template"].clone();
    manifest["checkpoint_sha256"] = created["checkpoint_sha256"].clone();
    run_document_assembly(
        &serde_json::to_vec(&manifest).unwrap(),
        &stage.join("master.checkpoint.json"),
        Path::new(&binary),
        &pin,
        &graph,
    )
    .unwrap();
    let stage_cp = fs::read(stage.join("master.checkpoint.json")).unwrap();
    let graph_cp = fs::read(graph.join("master.checkpoint.json")).unwrap();
    let proof = verify_analytic_occurrences(&graph_cp, &stage_cp, &plan).unwrap();
    assert_eq!(proof["verified_world_component_count"], 6);
    assert_eq!(proof["verified_clear_declared_void_count"], 2);
    assert_eq!(proof["native_graph"]["native_definition_count"], 1);
    assert_eq!(proof["native_graph"]["native_instance_count"], 2);
    assert_eq!(proof["native_graph"]["native_group_count"], 1);
    assert_eq!(proof["native_graph"]["persisted_material_bindings"], 3);
    assert_eq!(proof["native_occurrence_takeoff_supported"], false);
    let rows = proof["actual_world_components"].as_array().unwrap();
    let rings: Vec<_> = rows
        .iter()
        .filter(|v| v["shape"]["kind"] == "ring_prism")
        .collect();
    assert_eq!(rings.len(), 2);
    assert_eq!(rings[0]["shape"]["center_mm"], json!([18000, -7500]));
    assert_eq!(rings[1]["shape"]["center_mm"], json!([10000, -7500]));
    for r in rings {
        assert_eq!(r["shape"]["base_mm"], 750);
        assert_eq!(r["shape"]["inner_radius_mm"], 1500);
        assert_eq!(r["material"], "clay");
        assert_eq!(r["group"], "one-floor");
    }
    let baseline: Value = serde_json::from_slice(&graph_cp).unwrap();
    let last = baseline["cursor"].as_u64().unwrap() as usize - 1;
    for case in 0..4 {
        let mut cp = baseline.clone();
        let g = &mut cp["edits"][last]["document"];
        match case {
            0 => g["instances"][0]["metre_transform"][0][3] = json!(32.),
            1 => g["groups"][0]["members"] = json!([]),
            2 => g["objects"][0]["material"] = Value::Null,
            _ => g["objects"][0]["geometry"]["entity"]["archive"] = json!("{}"),
        }
        assert!(
            verify_analytic_occurrences(&serde_json::to_vec(&cp).unwrap(), &stage_cp, &plan)
                .is_err(),
            "{case}"
        );
    }
    let mut bad_plan = plan.clone();
    bad_plan["world_protected_voids"][0]["shape"] = json!({"kind":"disk_prism",
        "center_mm":[10000,-7500],"base_mm":875,"height_mm":1000,"radius_mm":250});
    // Added cavity assertion fails against the actual persisted center post.
    assert!(verify_analytic_occurrences(&graph_cp, &stage_cp, &bad_plan).is_err());
    println!("actual analytic graph output: {}", root.display());
}

#[test]
#[ignore = "actual pinned rounded-corner native body carriers, all quadrants and trim negatives"]
fn actual_native_rounded_corner_all_signed_quadrants() {
    let native = std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap();
    let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
    let out = std::path::PathBuf::from(std::env::var_os("TOMOAI_ROUNDED_QUADRANT_OUTPUT").unwrap());
    let bodies = (0..4)
        .map(|q| AnalyticBody {
            id: format!("arc-{q}"),
            shape: AnalyticShape::RoundedCornerBandLoft {
                center_mm: [(q as i64) * 6000, -2500],
                scale_datum_mm: None,
                base_mm: 125,
                height_mm: 4000,
                inner_radius_mm: 1000,
                outer_radius_mm: 1500,
                top_inner_radius_mm: if q % 2 == 0 { 500 } else { 2000 },
                top_outer_radius_mm: if q % 2 == 0 { 750 } else { 3000 },
                quadrant: q,
            },
        })
        .collect::<Vec<_>>();
    let result = run_analytic_native(&bodies, Path::new(&native), &pin, &out).unwrap();
    let raw = fs::read(out.join("master.checkpoint.json")).unwrap();
    let certificates = verify_analytic_checkpoint(&raw, &bodies).unwrap();
    assert_eq!(certificates.len(), 4);
    assert_eq!(json!(certificates), result["actual_solids"]);
    for c in &certificates {
        assert_eq!(c["vertices"], 8);
        assert_eq!(c["edges"], 12);
        assert_eq!(c["faces"], 6);
        assert_eq!(c["volume_m3"]["times_pi"], true);
    }
    let cp: Value = serde_json::from_slice(&raw).unwrap();
    let a: Value = serde_json::from_str(
        cp["snapshots"][cp["current"][0].as_u64().unwrap() as usize]["archive"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let b = bodies.iter().find(|b| a["id"] == b.id).unwrap();
    for (path, change) in [
        (
            [
                "edges",
                "0",
                "curve",
                "curve",
                "control_points",
                "1",
                "weight",
            ]
            .as_slice(),
            json!(1.5),
        ),
        (
            [
                "faces",
                "0",
                "surface",
                "surface",
                "control_points",
                "1",
                "pos",
                "x",
            ]
            .as_slice(),
            json!(0.125),
        ),
        (
            ["coedges", "19", "pcurve", "control_points", "0", "weight"].as_slice(),
            json!(1.5),
        ),
    ] {
        let mut bad = a.clone();
        let pointer = format!("/{}", path.join("/"));
        *bad.pointer_mut(&pointer).unwrap() = change;
        assert!(certify_analytic_body(&serde_json::to_vec(&bad).unwrap(), b).is_err());
    }
}
