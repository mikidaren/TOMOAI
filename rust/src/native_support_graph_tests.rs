use super::*;
use crate::reference_runner::run_agent_draft;

#[test]
#[ignore = "requires an explicitly pinned native CLI; writes isolated fixtures only"]
fn actual_native_vertical_support_and_binary64_overlap_refusal() {
    let cli = std::env::var_os("TOMOAI_ANALYTIC_NATIVE").expect("native executable");
    let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").expect("native pin");
    let root = std::env::temp_dir().join(format!(
        "tomoai-p11-real-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    for (case, z, h, top) in [("contact", 200, 240, 440), ("micro-overlap", 10, 200, 210)] {
        let leaf = |p: &str| json!({"instance":"unit","part":p,"repeat_index":0});
        let part = |key: &str, role: &str, base: i64, height: i64| {
            json!({"key":key,"role":role,
            "rect":{"origin_mm":[0,0,base],"size_mm":[1000,600,height]},
            "material":"stone","basis":"explicit_concept_assumption","photo_region_note":"generic contact fixture","repeats":[]})
        };
        let input = json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint",
            "units":"mm","building_key":"contact-fixture","evidence":{"kind":"explicit_concept"},
            "materials":[{"key":"stone","rgb":[140,145,150]}],
            "prototypes":[{"key":"module","extent_mm":[1000,600,1000],"parts":[part("base","floor",z,h),part("top","wall",top,200)],"protected_voids":[]}],
            "instances":[{"key":"unit","prototype":"module","group":"level","origin_mm":[125,0,0]}],
            "support_graph":{"schema":"tomoai.component-support-graph/1","anchors":[leaf("base")],
                "relations":[{"kind":"vertical_bearing","support":leaf("base"),"supported":leaf("top")}]}
        });
        let plan =
            crate::component_layout::prepare_component_layout(&serde_json::to_vec(&input).unwrap())
                .unwrap();
        assert_eq!(
            plan["declared_support"]["relations"][0]["nominal_contact_z_mm"],
            top
        );
        let out = root.join(case);
        let run = run_agent_draft(&plan, &json!({}), Path::new(&cli), &pin, &out);
        let stage = fs::read(out.join("geometry/master.checkpoint.json")).unwrap();
        let graph = fs::read(out.join("document/master.checkpoint.json")).unwrap();
        if case == "contact" {
            let proof = run.unwrap()["native_support_contact_proof"].clone();
            assert_eq!(proof["state"], "cold_native_contact_verified");
            let proof2 = verify_native_support(&graph, &stage, &plan).unwrap();
            assert_eq!(proof, proof2);
            assert_eq!(proof["relations"][0]["signed_gap_ticks"], "0");
            assert!(proof["relations"][0]["support_face_id"].is_string());
            assert!(proof["relations"][0]["supported_face_id"].is_string());
            assert_eq!(proof["structural_safety_assessed"], false);
            assert!(!out.join("support-diagnostic.json").exists());
        } else {
            assert!(run
                .unwrap_err()
                .message
                .contains("signed Z gap -88 * 2^-62 m"));
            assert!(!out.join("agent-draft-result.json").exists());
            let report: Value =
                serde_json::from_slice(&fs::read(out.join("support-diagnostic.json")).unwrap())
                    .unwrap();
            assert_eq!(
                report["first_issue"]["classification"],
                "declared_z_overlap"
            );
            assert_eq!(report["first_issue"]["signed_z_gap_ticks"], "-88");
            assert_eq!(report["checkpoint_sha256"], hash(&graph));
            assert_eq!(report["source_checkpoint_sha256"], hash(&stage));
            assert_eq!(report["verified_native_draft_available"], false);
            assert_eq!(report["structural_safety_assessed"], false);
            assert!(verify_native_support(&graph, &stage, &plan)
                .unwrap_err()
                .message
                .contains("-88"));
        }
    }
    println!("actual support geometry: {}", root.display());
}

#[test]
#[ignore = "requires independent actual native support fixtures"]
fn independent_cold_support_fixtures_are_not_reinterpreted() {
    let root =
        std::path::PathBuf::from(std::env::var_os("TOMOAI_SUPPORT_INDEPENDENT_FIXTURES").unwrap());
    for (case, gap) in [
        ("exact", None),
        ("global-raw-edge", None),
        ("raw-gap", Some("signed Z gap 40 * 2^-62 m")),
        ("raw-intrusion", Some("signed Z gap -88 * 2^-62 m")),
        ("global-raw-intrusion", Some("positive material overlap")),
        ("global-raw-face", Some("contact dimensionality differs")),
    ] {
        let folder = root.join(case);
        let seed = fs::read(folder.join("seed.json")).unwrap();
        let document = fs::read(folder.join("doc/master.checkpoint.json")).unwrap();
        let candidate =
            serde_json::from_slice(&fs::read(folder.join("candidate.json")).unwrap()).unwrap();
        let mut diagnostic = None;
        let actual =
            verify_native_support_with_diagnostic(&document, &seed, &candidate, &mut diagnostic);
        match gap {
            None => {
                let v = actual.unwrap();
                assert!(diagnostic.is_none());
                let rows = v["relations"].as_array().unwrap();
                assert_eq!(rows.len(), 2);
                assert!(rows.iter().all(|r| r["support_face_id"] == "f1"
                    && r["supported_face_id"] == "f0"
                    && r["signed_gap_ticks"] == "0"));
                assert_eq!(
                    v["clip_xy_ticks_order"],
                    json!(["lo_x", "lo_y", "hi_x", "hi_y"])
                );
                if case == "exact" {
                    assert_ne!(
                        rows[0]["support_native_identity"]["instance_id"],
                        rows[1]["support_native_identity"]["instance_id"]
                    );
                    assert_eq!(
                        rows[0]["support_native_identity"]["object_id"],
                        rows[1]["support_native_identity"]["object_id"]
                    );
                } else {
                    // This controlled fixture has one actual instance and distinct
                    // support bodies; do not fabricate two occurrence UUIDs.
                    assert_eq!(
                        rows[0]["support_native_identity"]["instance_id"],
                        rows[1]["support_native_identity"]["instance_id"]
                    );
                    assert_ne!(
                        rows[0]["support_native_identity"]["object_id"],
                        rows[1]["support_native_identity"]["object_id"]
                    );
                }
                assert_ne!(
                    rows[0]["support_native_identity"]["object_id"],
                    rows[0]["supported_native_identity"]["object_id"]
                );
                if case == "exact" {
                    let mut forged: Value = serde_json::from_slice(&document).unwrap();
                    let cursor = forged["cursor"].as_u64().unwrap() as usize;
                    let doc = forged["edits"].as_array_mut().unwrap()[..cursor]
                        .iter_mut()
                        .rev()
                        .find_map(|e| e.get_mut("document"))
                        .unwrap();
                    doc["source_omissions"] = json!([{"reason":"omitted_fixture_component"}]);
                    assert!(verify_native_support(
                        &serde_json::to_vec(&forged).unwrap(),
                        &seed,
                        &candidate
                    )
                    .is_err());
                }
            }
            Some(s) => {
                assert!(actual.unwrap_err().message.contains(s));
                let d = diagnostic.unwrap();
                let j = &d["first_issue"];
                assert_eq!(d["length_tick_unit"], "2^-62 m");
                assert_eq!(d["checkpoint_sha256"], hash(&document));
                assert_eq!(d["source_checkpoint_sha256"], hash(&seed));
                assert_eq!(d["details_complete"], false);
                let pair = j["pair"].as_array().unwrap();
                assert_eq!(pair.len(), 2);
                assert!(pair.iter().all(|r| r["native_instance_id"].is_string()
                    && r["native_object_id"].is_string()
                    && r["body_id"].is_string()));
                assert_ne!(pair[0]["native_object_id"], pair[1]["native_object_id"]);
                let external: Value =
                    serde_json::from_slice(&fs::read(folder.join("independent.json")).unwrap())
                        .unwrap();
                let expected = match case {
                    "raw-gap" | "raw-intrusion" => {
                        let independently_bound = external["edges"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .find(|e| {
                                e["support_owner"][0] == pair[0]["native_instance_id"]
                                    && e["support_owner"][1] == pair[0]["native_object_id"]
                            })
                            .unwrap();
                        assert_eq!(
                            independently_bound["supported_owner"][0],
                            pair[1]["native_instance_id"]
                        );
                        assert_eq!(
                            independently_bound["supported_owner"][1],
                            pair[1]["native_object_id"]
                        );
                        assert_eq!(pair[0]["face_id"], independently_bound["support_face"]);
                        assert_eq!(pair[1]["face_id"], independently_bound["supported_face"]);
                        assert_eq!(
                            j["signed_z_gap_ticks"],
                            independently_bound["ticks_2exp_minus62"]
                                .as_i64()
                                .unwrap()
                                .to_string()
                        );
                        assert_eq!(j["declared"], true);
                        if case == "raw-gap" {
                            "declared_z_gap"
                        } else {
                            "declared_z_overlap"
                        }
                    }
                    "global-raw-intrusion" | "global-raw-face" => {
                        assert_eq!(j["nominal_contact_dimension"], "edge");
                        assert_eq!(j["declared"], false);
                        for (i, axis) in ["x", "y", "z"].iter().enumerate() {
                            assert_eq!(
                                j["intersection_span_ticks"][*axis],
                                external["spans_ticks"][i]
                            );
                        }
                        if case == "global-raw-face" {
                            assert_eq!(j["raw_contact_axis"], "y");
                            assert!(pair.iter().all(|r| r["face_id"].is_string()));
                            "raw_undeclared_face_contact"
                        } else {
                            assert!(pair.iter().all(|r| r["face_id"].is_null()));
                            "raw_volume_overlap"
                        }
                    }
                    _ => unreachable!(),
                };
                assert_eq!(j["classification"], expected);
            }
        }
    }
}

fn lateral_plan_input(axis: &str, mode: &str) -> Value {
    let j = if axis == "x" { 0 } else { 1 };
    let part = |key: &str, origin, size| {
        json!({"key":key,"role":"other",
        "rect":{"origin_mm":origin,"size_mm":size},"material":"stone",
        "basis":"explicit_concept_assumption","photo_region_note":"unmeasured generic fixture","repeats":[]})
    };
    let leaf = |i: &str, p: &str| json!({"instance":i,"part":p,"repeat_index":0});
    let instance = |key: &str, origin| json!({"key":key,"prototype":"module","group":"one-floor","origin_mm":origin});
    let mut sz = [600, 600, 400];
    let (parts, instances, a, b) = if mode == "exact" {
        sz[j] = 240;
        let mut p = [0; 3];
        p[j] = 200;
        let mut q = [0; 3];
        q[j] = 440;
        (
            vec![part("part", [0, 0, 0], sz)],
            vec![instance("first", p), instance("second", q)],
            leaf("first", "part"),
            leaf("second", "part"),
        )
    } else {
        let (lo, w, hi) = if mode == "gap" {
            (240, 10, 250)
        } else {
            (10, 200, 210)
        };
        sz[j] = w;
        let mut p = [0; 3];
        p[j] = lo;
        let mut q = [0; 3];
        q[j] = hi;
        (
            vec![part("part-a", p, sz), part("part-b", q, sz)],
            vec![instance("first", [0, 0, 0])],
            leaf("first", "part-a"),
            leaf("first", "part-b"),
        )
    };
    json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint",
        "units":"mm","building_key":"contact-fixture","evidence":{"kind":"explicit_concept"},
        "materials":[{"key":"stone","rgb":[140,145,150]}],
        "prototypes":[{"key":"module","extent_mm":[1000,1000,1000],"parts":parts,"protected_voids":[]}],
        "instances":instances,"support_graph":{"schema":"tomoai.component-support-graph/2",
            "anchors":[a,b],"relations":[],"lateral_contacts":[{"axis":axis,"a":b,"b":a}]}})
}

#[test]
fn lateral_intent_does_not_forge_bearing_or_complete_anchors() {
    let prepare = |v: &Value| {
        crate::component_layout::prepare_component_layout(&serde_json::to_vec(v).unwrap())
    };
    let good = lateral_plan_input("x", "exact");
    let out = prepare(&good).unwrap();
    let s = &out["declared_support"];
    assert_eq!(s["relations"], json!([]));
    assert_eq!(
        s["lateral_contacts"][0]["negative_side"]["selector"]["instance"],
        "first"
    );
    let mut reordered = good.clone();
    reordered["support_graph"]["lateral_contacts"][0]["a"] =
        good["support_graph"]["lateral_contacts"][0]["b"].clone();
    reordered["support_graph"]["lateral_contacts"][0]["b"] =
        good["support_graph"]["lateral_contacts"][0]["a"].clone();
    assert_eq!(prepare(&reordered).unwrap(), out);
    let mut missing = good.clone();
    missing["support_graph"]["anchors"]
        .as_array_mut()
        .unwrap()
        .pop();
    assert!(prepare(&missing)
        .unwrap_err()
        .message
        .contains("support_anchor"));
    let mut foreign = good.clone();
    foreign["support_graph"]["lateral_contacts"][0]["axis"] = json!("y");
    assert!(prepare(&foreign).is_err());
    let mut undeclared = good.clone();
    undeclared["instances"].as_array_mut().unwrap().push(json!({
        "key":"third","prototype":"module","group":"one-floor","origin_mm":[680,0,0]
    }));
    undeclared["support_graph"]["anchors"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "instance":"third","part":"part","repeat_index":0
        }));
    assert!(prepare(&undeclared)
        .unwrap_err()
        .message
        .contains("support_undeclared_contact"));
    let mut dupe = good.clone();
    let reversed = dupe["support_graph"]["lateral_contacts"][0].clone();
    dupe["support_graph"]["lateral_contacts"]
        .as_array_mut()
        .unwrap()
        .push(reversed);
    assert!(prepare(&dupe)
        .unwrap_err()
        .message
        .contains("support_lateral_edge"));
    let mut v1 = good;
    v1["support_graph"]["schema"] = json!("tomoai.component-support-graph/1");
    assert!(prepare(&v1).is_err());
}

#[test]
#[ignore = "requires a pinned native executable; four isolated real graphs; no model"]
fn actual_native_lateral_v2_contacts_on_x_y_and_two_refusals() {
    let cli = std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap();
    let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
    let root = std::env::temp_dir().join(format!(
        "tomoai-lateral-real-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    for (axis, mode, err) in [
        ("x", "exact", None),
        ("y", "exact", None),
        ("x", "gap", Some(("declared_lateral_gap", "40"))),
        ("x", "overlap", Some(("declared_lateral_overlap", "-88"))),
    ] {
        let input = lateral_plan_input(axis, mode);
        let plan =
            crate::component_layout::prepare_component_layout(&serde_json::to_vec(&input).unwrap())
                .unwrap();
        let out = root.join(format!("{axis}-{mode}"));
        let actual = run_agent_draft(&plan, &json!({}), Path::new(&cli), &pin, &out);
        let seed = fs::read(out.join("geometry/master.checkpoint.json")).unwrap();
        let graph = fs::read(out.join("document/master.checkpoint.json")).unwrap();
        if let Some((code, ticks)) = err {
            assert!(actual.is_err());
            assert!(!out.join("agent-draft-result.json").exists());
            let d: Value =
                serde_json::from_slice(&fs::read(out.join("support-diagnostic.json")).unwrap())
                    .unwrap();
            assert_eq!(d["first_issue"]["classification"], code);
            assert_eq!(d["first_issue"]["declared_contact_axis"], axis);
            assert_eq!(d["first_issue"]["signed_normal_gap_ticks"], ticks);
            assert_eq!(d["checkpoint_sha256"], hash(&graph));
        } else {
            let proof = actual.unwrap()["native_support_contact_proof"].clone();
            assert_eq!(proof, verify_native_support(&graph, &seed, &plan).unwrap());
            assert_eq!(proof["schema"], "tomoai.native-support-contact-proof/2");
            assert_eq!(proof["relations"], json!([]));
            let r = &proof["lateral_contacts"][0];
            assert_eq!(r["axis"], axis);
            assert_eq!(r["signed_normal_gap_ticks"], "0");
            let a = &r["negative_native_identity"];
            let b = &r["positive_native_identity"];
            for k in [
                "native_instance_id",
                "native_definition_id",
                "native_object_id",
                "face_id",
            ] {
                assert!(a[k].is_string() && b[k].is_string(), "{k}");
            }
            assert_ne!(a["native_instance_id"], b["native_instance_id"]);
            assert_eq!(a["native_definition_id"], b["native_definition_id"]);
            assert_eq!(a["native_object_id"], b["native_object_id"]);
            assert_ne!(a["face_id"], b["face_id"]);
        }
    }
    println!("actual native lateral output: {}", root.display());
}
