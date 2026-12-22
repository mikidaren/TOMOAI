use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tomoai_core::drawing_annotation::review_drawing_annotations;
fn sha(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn source(id: &str, text: &str, role: &str, parent_hash: &str, parent_bytes: u64) -> Value {
    let h = sha(text.as_bytes());
    let parent_id = format!("{id}-pdf");
    let receipt = json!({"schema":"tomoai.source-receipt/1","sourceId":id,"publisher":"Fixture or CC BY drawing author","title":"Derived layout text","source":{"kind":"host_local_ref","reference":id},"acquisition":{"kind":"bytes","acquiredUtc":"2026-12-22","mediaType":"text/plain","bytes":text.len(),"sha256":h,"retention":"available_for_local_recheck"},"rights":{"kind":"unknown"},"claims":[]});
    let parent = json!({"schema":"tomoai.source-receipt/1","sourceId":parent_id,"publisher":"Fixture or CC BY drawing author","title":"PDF source","source":{"kind":"host_local_ref","reference":parent_id},"acquisition":{"kind":"bytes","acquiredUtc":"2026-12-22","mediaType":"application/pdf","bytes":parent_bytes,"sha256":parent_hash,"retention":"receipt_only"},"rights":{"kind":"unknown"},"claims":[]});
    let deriv = json!({"schema":"tomoai.derivation-receipt/1","parentSourceId":parent_id,"parentSha256":parent_hash,"outputSha256":h,"toolVersion":"pdftotext 25.03.0 or fixture","operation":"layout extraction","dispositionRef":id,"errorBoundRef":null});
    json!({"receipt_json":receipt.to_string(),"parent_receipt_json":parent.to_string(),"derivation_receipt_json":deriv.to_string(),"text":text,"role":role})
}
fn req(src: Vec<Value>) -> Value {
    json!({"schema":"tomoai.drawing-annotation-review/1","prompt":"我给你一份PDF图纸，帮我把图纸里的建筑建模建出来。","sources":src,"type_witness":{"mode":"conceptual_reusable_door_type_not_actual_host","wall_depth_mm":125,"jamb_margin_mm":250,"lintel_margin_mm":250}})
}
fn run(r: &Value) -> tomoai_core::types::Result<Value> {
    review_drawing_annotations(r.to_string().as_bytes())
}
#[test]
fn real_public_drawing_text_yields_reported_levels_and_door_type_without_ifc() {
    // Only published CC-BY PDF derived text is provided to production.
    const SECTION: &str =
        include_str!("../benchmarks/wish/barraca-drawing-annotations/0400-layout.txt");
    const JOINERY: &str =
        include_str!("../benchmarks/wish/barraca-drawing-annotations/0500-layout.txt");
    assert_eq!(
        sha(SECTION.as_bytes()),
        "49cd7d72e5894353113541f8a0aaf46c50f7f495daede31708b48e2a41e8c5c2"
    );
    assert_eq!(
        sha(JOINERY.as_bytes()),
        "de0501c1593c4d5dae6ff29cd6e296e0fad1b9cadbf658b22e35476d30a67d7e"
    );
    let q = req(vec![
        source(
            "section",
            SECTION,
            "section",
            "a11a446a38503f7d08e501d26c4795c2386e5e6b9cf38f73677374d5f2079755",
            206707,
        ),
        source(
            "joinery",
            JOINERY,
            "plan_joinery",
            "366af23afc96e9a9a385b0e3430d7dd5c8e3fd065a6f1cb4ac79cc23fba1f420",
            133634,
        ),
    ]);
    let r = run(&q).unwrap();
    assert_eq!(r["stacked_door_sized_pairs"].as_array().unwrap().len(), 2);
    for p in r["stacked_door_sized_pairs"].as_array().unwrap() {
        assert_eq!(p["upper"]["value_mm"], 1000);
        assert_eq!(p["lower"]["value_mm"], 2150);
        assert_eq!(p["view_hint"], "ground_plan_lexical_view");
    }
    let levels = r["level_observations"].as_array().unwrap();
    assert_eq!(levels.len(), 6);
    assert_eq!(
        levels
            .iter()
            .filter(|x| x["role"] == "attic_level"
                && x["rounded_interval_twice_mm"] == json!([5470, 5490]))
            .count(),
        2
    );
    assert_eq!(
        levels
            .iter()
            .filter(|x| x["role"] == "foundation_level" && x["token"]["value_mm"] == -240)
            .count(),
        2
    );
    assert_eq!(r["type_witness"]["width_mm"], 1000);
    assert_eq!(r["type_witness"]["height_mm"], 2150);
    assert_eq!(r["type_witness"]["actual_host_wall_bound"], false);
    assert_eq!(
        r["candidate_native_batch"]["commands"][0]["profile"]["outer"]
            .as_array()
            .unwrap()
            .len(),
        8
    );
    assert_eq!(r["execution_authorized"], false);
}
#[test]
fn malformed_or_conflicting_annotation_does_not_make_type() {
    let section = "Ground floor\n0.00 m\nGround floor\n0.10 m\n";
    let joinery = "  1.00 m\n  2.15 m\nGround floor plan\n";
    let p = req(vec![
        source("section", section, "section", &"a".repeat(64), 100),
        source("joinery", joinery, "plan_joinery", &"b".repeat(64), 100),
    ]);
    assert!(run(&p).is_err());
    let mut q = req(vec![
        source(
            "sec",
            "Ground floor\n0.00 m\n",
            "section",
            &"a".repeat(64),
            100,
        ),
        source(
            "join",
            "  1.00 m²\n  2.15 m\nGround floor plan\n",
            "plan_joinery",
            &"b".repeat(64),
            100,
        ),
    ]);
    assert!(run(&q).is_err());
    q["sources"][0]["text"] = json!("Ground floor\n1.00 m\n");
    assert!(run(&q).is_err());
}
