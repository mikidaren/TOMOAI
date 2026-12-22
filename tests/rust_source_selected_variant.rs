use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tomoai_core::{
    reference_numeric_ledger::review_numeric_ledger,
    reference_source_variant::prepare_source_variant,
};
fn sha(s: &str) -> String {
    Sha256::digest(s.as_bytes())
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn source(id: &str, text: &str) -> Value {
    let r = json!({"schema":"tomoai.source-receipt/1","sourceId":id,"publisher":"Fixture","title":"Synthetic reported dimensions","source":{"kind":"host_local_ref","reference":id},"acquisition":{"kind":"bytes","acquiredUtc":"2026-12-22","mediaType":"text/plain","bytes":text.len(),"sha256":sha(text),"retention":"available_for_local_recheck"},"rights":{"kind":"unknown"},"claims":[]});
    json!({"receipt_json":r.to_string(),"text":text,"subject":"Example reference","epoch":"reported","datum":"nominal","decimal_style":"dot"})
}
fn fixture() -> Value {
    let frame = json!({"origin_mm":[0,0,0],"length_mm":12000,"depth_mm":8000,"platform_z_mm":2000,"platform_thickness_mm":250,"roof_z_mm":8000,"roof_thickness_mm":250,"slab_elevations_mm":[4500],"slab_thickness_mm":200,"parapet_height_mm":500,"parapet_thickness_mm":100,
 "supports":{"first_origin_mm":[0,0,0],"count_x":2,"count_y":2,"pitch_x_mm":8000,"pitch_y_mm":5000,"top_width_mm":600,"bottom_width_mm":400,"depth_mm":600,"height_mm":2000},
 "claims":[{"id":"declared","basis":"explicit_concept_assumption","reference":"fixture","statement":"Explicit synthetic geometry."}],"claim_refs":["declared"]});
    let session = json!({"schema":"tomoai.reference-session/1","prompt":"用公开资料重建参考建筑","evidence":{"subject":"Example reference","frame":frame,"facades":[]}});
    let ledger = json!({"schema":"tomoai.reference-numeric-ledger/1","subject":"Example reference","sources":[source("one","Building 12.18 m long, 8.41 m wide."),source("two","4 piliers et 2 portiques, espacés de 8.38 m.")]});
    let rs = review_numeric_ledger(ledger.to_string().as_bytes()).unwrap();
    let select = |role: &str, id: &str| {
        let o = rs["observations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["source_id"] == id && x["role"] == role)
            .unwrap();
        json!({"source_id":id,"source_sha256":o["source_sha256"],"number_byte_span":o["number_byte_span"],"role":role})
    };
    let sj = session.to_string();
    let lj = ledger.to_string();
    json!({"schema":"tomoai.reference-source-selected-variant/1","base_session_json":sj,"base_session_sha256":sha(&sj),"ledger_json":lj,"ledger_sha256":sha(&lj),"envelope_length":select("length","one"),"envelope_width":select("width","one"),"portal_pitch":select("portal_frame_pitch","two"),"portal_count":select("portal_frame_count","two"),"column_count":select("column_count","two"),"envelope_mapping":"adjacent_dimension_pair_same_source_host_reviewed","station_mapping":"portal_frames_as_x_stations_and_column_count_as_xy_grid_concept","anchor_policy":"keep_left_station_fixed"})
}
#[test]
fn selected_numeric_values_are_rederived_and_original_frame_is_not_mutated() {
    let req = fixture();
    let v = prepare_source_variant(req.to_string().as_bytes()).unwrap();
    assert_eq!(v["changes"]["length_mm"], json!([12000, 12180]));
    assert_eq!(v["changes"]["depth_mm"], json!([8000, 8410]));
    assert_eq!(v["changes"]["portal_pitch_mm"], json!([8000, 8380]));
    assert_eq!(v["base_component_count"], v["component_count"]);
    let base: Value = serde_json::from_str(req["base_session_json"].as_str().unwrap()).unwrap();
    let next: Value = serde_json::from_str(v["effective_session_json"].as_str().unwrap()).unwrap();
    assert_eq!(base["evidence"]["frame"]["length_mm"], 12000);
    assert_eq!(next["evidence"]["frame"]["length_mm"], 12180);
    assert_eq!(
        next["evidence"]["frame"]["slab_elevations_mm"],
        base["evidence"]["frame"]["slab_elevations_mm"]
    );
    assert_eq!(
        next["evidence"]["frame"]["supports"]["first_origin_mm"],
        base["evidence"]["frame"]["supports"]["first_origin_mm"]
    );
    assert_eq!(v["execution_authorized"], false);
    assert_eq!(v["original_geometry_unchanged"], true);
}
#[test]
fn no_forged_values_wrong_digest_or_role() {
    for case in 0..5 {
        let mut r = fixture();
        match case {
            0 => r["base_session_sha256"] = json!("a".repeat(64)),
            1 => r["portal_pitch"]["source_sha256"] = json!("a".repeat(64)),
            2 => r["portal_pitch"]["role"] = json!("length"),
            3 => r["envelope_width"]["value_mm"] = json!(8000),
            _ => r["anchor_policy"] = json!("auto_shift"),
        }
        assert!(
            prepare_source_variant(r.to_string().as_bytes()).is_err(),
            "{case}"
        );
    }
}
