use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tomoai_core::evidence_reference_concept::prepare_evidence_concept;
fn sha(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn source(id: &str, t: &str) -> Value {
    let receipt = json!({"schema":"tomoai.source-receipt/1","sourceId":id,"publisher":"Fixture","title":"Synthetic source text","source":{"kind":"host_local_ref","reference":id},"acquisition":{"kind":"bytes","acquiredUtc":"2026-12-22","mediaType":"text/plain","bytes":t.len(),"sha256":sha(t.as_bytes()),"retention":"available_for_local_recheck"},"rights":{"kind":"unknown"},"claims":[]});
    json!({"receipt_json":receipt.to_string(),"text":t,"subject":"Example pilotis building","epoch":"reported","datum":"nominal","decimal_style":"dot"})
}
fn input() -> Value {
    let ledger = json!({"schema":"tomoai.reference-numeric-ledger/1","subject":"Example pilotis building","sources":[source("envelope","Building 24 m long, 12 m wide."),source("stations","8 piliers et 4 portiques en béton, espacés de 6 m."),source("support","8 pilotis de 3 mètres de haut."),source("terrace","8 niveaux de planchers. Le toit-terrasse à 24 m. de hauteur.")]});
    let (w, h) = (320usize, 240usize);
    let mut rgb = vec![215u8; w * h * 3];
    for x in 30..=290usize {
        let (top, u, cols) = if x <= 220 {
            (
                95. - 65. * (x - 30) as f64 / 190.,
                (x - 30) as f64 / 190.,
                12.,
            )
        } else {
            (
                30. + 28. * (x - 220) as f64 / 70.,
                (x - 220) as f64 / 70.,
                5.,
            )
        };
        for y in top.ceil() as usize..195 {
            let v = (y as f64 - top) / (195. - top);
            let in_win = ((u * cols).fract() > 0.23 && (u * cols).fract() < 0.75)
                && ((v * 8.).fract() > 0.20 && (v * 8.).fract() < 0.75)
                && x.abs_diff(220) > 3;
            let col = if in_win {
                25
            } else if x <= 220 {
                100
            } else {
                138
            };
            rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].fill(col);
        }
    }
    let hex = rgb.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let lj = ledger.to_string();
    json!({"schema":"tomoai.evidence-reference-concept/1","prompt":"根据公开资料把示例架空建筑建成可编辑模型","ledger_json":lj,"ledger_sha256":sha(lj.as_bytes()),"envelope_source_id":"envelope","station_source_id":"stations","support_source_id":"support","terrace_source_id":"terrace","image":{"source_image_sha256":"a".repeat(64),"rgb_sha256":sha(&rgb),"width":w,"height":h,"rgb_hex":hex},"policy":"mixed_source_pilotis_uniform_slabs_visual_concept_v1"})
}
#[test]
fn no_frame_table_is_needed_and_reported_values_not_rounded() {
    let q = input();
    let v = prepare_evidence_concept(q.to_string().as_bytes()).unwrap();
    assert_eq!(v["reported_inputs"]["length_mm"], 24000);
    assert_eq!(v["reported_inputs"]["portal_pitch_mm"], 6000);
    assert_eq!(v["reported_inputs"]["column_count"], 8);
    assert_eq!(v["reported_inputs"]["terrace_top_mm"], 24000);
    assert_eq!(
        v["assumed_derived_inputs"]["concept_interior_slab_bottoms_mm"]
            .as_array()
            .unwrap()
            .len(),
        6
    );
    assert_eq!(v["manual_component_table_or_frame_not_supplied"], true);
    assert_eq!(v["physical_layout_not_verified"], true);
    assert!(v["component_count"].as_u64().unwrap() > 8);
    assert!(v["facade_layout_decisions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x["mode"] == "direct_observation_only"
            && x["explicit_no_repeated_inference"] == true));
}
#[test]
fn refuses_missing_scope_digest_and_handwritten_frame() {
    for j in 0..4 {
        let mut p = input();
        match j {
            0 => p["ledger_sha256"] = json!("b".repeat(64)),
            1 => p["station_source_id"] = json!("missing"),
            2 => p["policy"] = json!("survey"),
            _ => p["frame"] = json!({}),
        }
        assert!(
            prepare_evidence_concept(p.to_string().as_bytes()).is_err(),
            "{j}"
        );
    }
}

#[test]
fn lexical_source_roles_unique_then_source_conflict_requires_user_choice() {
    use tomoai_core::reference_role_selection::review_reference_roles;
    let q = input();
    let mut ledger: Value = serde_json::from_str(q["ledger_json"].as_str().unwrap()).unwrap();
    let r = review_reference_roles(q["prompt"].as_str().unwrap(), ledger.to_string().as_bytes())
        .unwrap();
    assert_eq!(r["groups"].as_array().unwrap().len(), 4);
    assert_eq!(r["groups"][1]["state"], "unique_lexical_candidate");
    assert_eq!(
        r["groups"][1]["options"][0]["selected_observations"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(r["groups"][2]["state"], "unique_lexical_candidate");
    assert_eq!(r["groups"][3]["state"], "unique_lexical_candidate");
    assert_eq!(r["execution_authorized"], false);
    ledger["sources"]
        .as_array_mut()
        .unwrap()
        .push(source("other-envelope", "Building 26 m long, 12 m wide."));
    let r = review_reference_roles(q["prompt"].as_str().unwrap(), ledger.to_string().as_bytes())
        .unwrap();
    assert_eq!(r["groups"][0]["state"], "needs_source_choice");
    assert_eq!(r["groups"][0]["options"].as_array().unwrap().len(), 2);
    assert!(r["proposed_unique_source_ids"]
        .get("envelope_source_id")
        .is_none());
    assert_eq!(r["next_question"], "整体长宽采用哪份公开资料？");
    assert!(
        review_reference_roles(q["prompt"].as_str().unwrap(), r.to_string().as_bytes()).is_err()
    );
    ledger["sources"][0]["text"] = json!("forged old digest");
    assert!(
        review_reference_roles(q["prompt"].as_str().unwrap(), ledger.to_string().as_bytes())
            .is_err()
    );
}

#[test]
fn detail_evidence_does_not_mutate_candidate_assembly() {
    use tomoai_core::facade_observation::{review_facade, review_facade_with_detail};
    let q = input();
    let concept = prepare_evidence_concept(q.to_string().as_bytes()).unwrap();
    let session: Value =
        serde_json::from_str(concept["effective_session_json"].as_str().unwrap()).unwrap();
    for f in session["evidence"]["facades"].as_array().unwrap() {
        let bytes = f.to_string();
        let original = review_facade(bytes.as_bytes()).unwrap();
        let mut detailed = review_facade_with_detail(bytes.as_bytes()).unwrap();
        let d = detailed
            .as_object_mut()
            .unwrap()
            .remove("detail_evidence")
            .unwrap();
        assert_eq!(d["can_generate_geometry"], false);
        assert_eq!(
            d["traces"].as_array().unwrap().len(),
            original["candidate_region_count"].as_u64().unwrap() as usize
        );
        assert_eq!(original, detailed);
    }
}

#[test]
fn an_incomplete_contrary_source_is_not_silently_discarded() {
    use tomoai_core::reference_role_selection::review_reference_roles;
    let q = input();
    let mut ledger: Value = serde_json::from_str(q["ledger_json"].as_str().unwrap()).unwrap();
    ledger["sources"]
        .as_array_mut()
        .unwrap()
        .push(source("partial-stations", "9 piliers."));
    let r = review_reference_roles(q["prompt"].as_str().unwrap(), ledger.to_string().as_bytes())
        .unwrap();
    assert_eq!(r["groups"][1]["state"], "needs_source_choice");
    assert_eq!(r["groups"][1]["partial_source_conflict"], true);
    assert!(r["proposed_unique_source_ids"]
        .get("station_source_id")
        .is_none());
}
