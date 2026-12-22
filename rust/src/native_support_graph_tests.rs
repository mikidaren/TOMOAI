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
        } else {
            assert!(run
                .unwrap_err()
                .message
                .contains("signed Z gap -88 * 2^-62 m"));
            assert!(!out.join("agent-draft-result.json").exists());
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
        let actual = verify_native_support(&document, &seed, &candidate);
        match gap {
            None => {
                let v = actual.unwrap();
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
            Some(s) => assert!(actual.unwrap_err().message.contains(s)),
        }
    }
}
