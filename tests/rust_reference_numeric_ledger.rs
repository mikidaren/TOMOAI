//! Actual lexical observations on independent fixture text, not surveys.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tomoai_core::reference_numeric_ledger::review_numeric_ledger;
fn sha(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn source(id: &str, text: &str, decimal: &str, epoch: &str, datum: &str) -> Value {
    let receipt = json!({"schema":"tomoai.source-receipt/1","sourceId":id,"publisher":"Fixture author","title":"Synthetic source","source":{"kind":"host_local_ref","reference":id},"acquisition":{"kind":"bytes","acquiredUtc":"2026-12-22","mediaType":"text/plain","bytes":text.len(),"sha256":sha(text.as_bytes()),"retention":"available_for_local_recheck"},"rights":{"kind":"unknown"},"claims":[]});
    json!({"receipt_json":receipt.to_string(),"text":text,"subject":"Example subject","epoch":epoch,"datum":datum,"decimal_style":decimal})
}
fn request(sources: Vec<Value>) -> Value {
    json!({"schema":"tomoai.reference-numeric-ledger/1","subject":"Example subject","sources":sources})
}
fn run(p: &Value) -> tomoai_core::types::Result<Value> {
    review_numeric_ledger(p.to_string().as_bytes())
}
#[test]
fn numeric_offsets_units_and_approximate_dual_unit() {
    let content="Example room is 42 meters (138 feet) long, 10 meters (33 feet) wide, and 15 meters (49 feet) high. Column spacing 3.66 m; slab thickness 25 cm; 34 columns; 6 floors.";
    let p = request(vec![source("one", content, "dot", "design", "relative")]);
    let r = run(&p).unwrap();
    let observations = r["observations"].as_array().unwrap();
    let expected = [
        ("length", 42000),
        ("width", 10000),
        ("height", 15000),
        ("column_pitch", 3660),
        ("slab_thickness", 250),
        ("column_count", 34),
        ("floor_count", 6),
    ];
    assert_eq!(observations.len(), expected.len(), "{r}");
    for (o, (role, value)) in observations.iter().zip(expected) {
        assert_eq!(o["role"], role);
        assert_eq!(o["normalized_value"], value);
        let a = o["number_byte_span"][0].as_u64().unwrap() as usize;
        let b = o["number_byte_span"][1].as_u64().unwrap() as usize;
        assert_eq!(&content[a..b], o["raw_number"].as_str().unwrap());
        assert_eq!(o["source_sha256"], sha(content.as_bytes()));
    }
    assert_eq!(observations[0]["approximate_alternate_unit"], "138 feet");
    assert_eq!(r["execution_authorized"], false);
    assert_eq!(r["values_not_survey_certified"], true);
    assert_eq!(
        r["unobserved_roles"],
        json!([
            "clear_height",
            "level_count",
            "portal_frame_count",
            "portal_frame_pitch",
            "support_height",
            "roof_terrace_elevation",
            "glazing_width",
            "glazing_height",
            "slab_level_count",
            "building_depth",
            "storeys_below_terrace",
            "interior_street_count",
            "floors_served_per_interior_street"
        ])
    );
    assert_eq!(run(&p).unwrap(), r);
}
#[test]
fn conflict_no_average_or_epoch_merging() {
    let p = request(vec![
        source(
            "a",
            "Bâtiment: 13,75 m de long, 8,4 m de large.",
            "comma",
            "historic",
            "nominal",
        ),
        source("b", "Building 14 m long.", "dot", "historic", "nominal"),
        source("c", "Building 15 m long.", "dot", "modern", "nominal"),
        source(
            "d",
            "Building 16 m long.",
            "dot",
            "modern",
            "different datum",
        ),
    ]);
    let r = run(&p).unwrap();
    let d = r["decisions"].as_array().unwrap();
    let historic = d
        .iter()
        .find(|x| x["role"] == "length" && x["epoch"] == "historic")
        .unwrap();
    assert_eq!(historic["state"], "conflicting_reported_values");
    assert_eq!(historic["alternatives"][0]["normalized_value"], 13750);
    assert_eq!(historic["alternatives"][1]["normalized_value"], 14000);
    assert_eq!(d.iter().filter(|x| x["role"] == "length").count(), 3);
}
#[test]
fn byte_binding_wrong_subject_and_derivation_are_refused() {
    let mut p = request(vec![source("one", "10 m long.", "dot", "epoch", "datum")]);
    p["sources"][0]["text"] = json!("11 m long.");
    assert!(run(&p).is_err());
    let mut p = request(vec![source("one", "10 m long.", "dot", "epoch", "datum")]);
    p["sources"][0]["subject"] = json!("Other");
    assert!(run(&p).is_err());
    let mut p = request(vec![source("one", "10 m long.", "dot", "epoch", "datum")]);
    p["sources"][0]["parent_receipt_json"] = json!("{}");
    assert!(run(&p).is_err());
    let mut p = request(vec![
        source("one", "10 m long.", "dot", "epoch", "datum"),
        source("one", "11 m long.", "dot", "epoch", "datum"),
    ]);
    assert!(run(&p).is_err());
    p["sources"][1]["receipt_json"] = json!("{}");
    assert!(run(&p).is_err());
}
#[test]
fn area_scale_signed_range_and_conflicting_dual_units_not_dimensions() {
    let content="Building height: 12 m². Width: 54 cm³. 39.58 m²; 1:50; dimensions 4.4 x 9.2. 3–8 m long. 42 m (138 inches) long. Length -5 m. Height: 1.333 in.";
    let p = request(vec![source("one", content, "dot", "epoch", "datum")]);
    let r = run(&p).unwrap();
    assert_eq!(r["observations"], json!([]), "{r}");
    assert!(r["rejected"].as_array().unwrap().len() >= 3);
}
#[test]
fn actual_frame_audit_does_not_overwrite_conflicting_nominal_size() {
    let frame = json!({"origin_mm":[0,0,0],"length_mm":12000,"depth_mm":8000,"platform_z_mm":2000,"platform_thickness_mm":250,"roof_z_mm":8000,"roof_thickness_mm":250,"slab_elevations_mm":[4500],"slab_thickness_mm":200,"parapet_height_mm":500,"parapet_thickness_mm":100,
 "supports":{"first_origin_mm":[0,0,0],"count_x":2,"count_y":2,"pitch_x_mm":8000,"pitch_y_mm":5000,"top_width_mm":600,"bottom_width_mm":400,"depth_mm":600,"height_mm":2000},
 "claims":[{"id":"declared","basis":"explicit_concept_assumption","reference":"fixture","statement":"Explicit synthetic geometry."}],"claim_refs":["declared"]});
    let session = json!({"schema":"tomoai.reference-session/1","prompt":"用公开资料重建参考建筑","evidence":{"subject":"Example subject","frame":frame,"facades":[]}});
    let ledger = request(vec![source(
        "a",
        "Building 11 m long, 8 m wide, 9 m high, 4 columns, column spacing 8 m.",
        "dot",
        "historic",
        "relative",
    )]);
    let mut req = json!({"schema":"tomoai.reference-frame-numeric-audit/1","reference_session_json":session.to_string(),"ledger_json":ledger.to_string(),"selected_epoch":"historic","selected_datum":"relative"});
    let v =
        tomoai_core::reference_numeric_ledger::audit_reference_frame(req.to_string().as_bytes())
            .unwrap();
    assert!(v["planned_component_count"].as_u64().unwrap() > 0);
    assert_eq!(v["fields"][0]["state"], "differs_from_reported_candidate");
    assert_eq!(v["fields"][0]["declared_model_value"], 12000);
    assert_eq!(
        v["fields"][1]["state"],
        "matches_reported_candidate_not_verified"
    );
    assert_eq!(
        v["fields"][2]["state"],
        "requires_field_semantics_and_datum_binding"
    );
    assert_eq!(
        v["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["field"] == "frame.supports.count_x_times_count_y")
            .unwrap()["state"],
        "requires_field_semantics_and_datum_binding"
    );
    assert_eq!(v["geometry_changed"], false);
    assert_eq!(v["execution_authorized"], false);
    req["selected_epoch"] = json!("new");
    let v =
        tomoai_core::reference_numeric_ledger::audit_reference_frame(req.to_string().as_bytes())
            .unwrap();
    assert_eq!(v["fields"][0]["state"], "unbound_assumption");
}

#[test]
fn french_portal_frames_separate_pillars_and_level_count() {
    let p=request(vec![source("a","L’édifice possède 34 piliers et 17 portiques en béton, espacés de 8,38 m. Le bâtiment comporte 18 niveaux et 9 étages.","comma","historic","nominal")]);
    let v = run(&p).unwrap();
    let pairs = v["observations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["role"].as_str().unwrap(),
                r["normalized_value"].as_i64().unwrap(),
            )
        })
        .collect::<Vec<_>>();
    for x in [
        ("column_count", 34),
        ("portal_frame_count", 17),
        ("portal_frame_pitch", 8380),
        ("level_count", 18),
        ("floor_count", 9),
    ] {
        assert!(pairs.contains(&x), "{v}");
    }
}

#[test]
fn roof_terrace_and_support_height_are_not_overall_building_height() {
    let p=request(vec![source("a","Building height: 56 m. 34 pilotis de 8 mètres de haut. Le toit-terrasse à 55 m. de hauteur.","comma","historic","nominal")]);
    let v = run(&p).unwrap();
    let pairs = v["observations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["role"].as_str().unwrap(),
                r["normalized_value"].as_i64().unwrap(),
            )
        })
        .collect::<Vec<_>>();
    assert!(pairs.contains(&("height", 56000)));
    assert!(pairs.contains(&("support_height", 8000)));
    assert!(pairs.contains(&("roof_terrace_elevation", 55000)));
    assert!(!pairs.contains(&("height", 8000)) && !pairs.contains(&("height", 55000)));
}

#[test]
fn facade_glazing_and_building_depth_are_separate_observations() {
    let p=request(vec![source("a","L’ensemble du bâtiment mesure 137 m. de longueur et 24,50 m. d’épaisseur. Un vitrage de 3,66 m. de largeur et 4,80 m. de hauteur. 18 niveaux de planchers. 2,26 m. sous plafond.","comma","historic","nominal")]);
    let v = run(&p).unwrap();
    let pairs = v["observations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["role"].as_str().unwrap(),
                r["normalized_value"].as_i64().unwrap(),
            )
        })
        .collect::<Vec<_>>();
    for x in [
        ("length", 137000),
        ("building_depth", 24500),
        ("glazing_width", 3660),
        ("glazing_height", 4800),
        ("slab_level_count", 18),
        ("clear_height", 2260),
    ] {
        assert!(pairs.contains(&x), "{v}");
    }
    assert!(
        !pairs.contains(&("width", 3660))
            && !pairs.contains(&("height", 4800))
            && !pairs.contains(&("level_count", 18))
    );
}

#[test]
fn same_building_source_feature_size_not_promoted_to_overall_dimensions() {
    let p=request(vec![source("one","L’appartement standard fait 4 mètres de large pour 21 mètres de long. L’immeuble mesure 137 m de long. Une piste de course de 300 m de longueur.","comma","epoch","datum")]);
    let v = run(&p).unwrap();
    let rows = v["decisions"].as_array().unwrap();
    let lengths = rows
        .iter()
        .filter(|r| r["role"] == "length")
        .collect::<Vec<_>>();
    assert_eq!(lengths.len(), 3);
    assert_eq!(
        lengths
            .iter()
            .find(|r| r["entity_scope_hint"] == "building_envelope_lexical_context")
            .unwrap()["alternatives"][0]["normalized_value"],
        137000
    );
    assert_eq!(
        lengths
            .iter()
            .find(|r| r["entity_scope_hint"] == "space_lexical_context")
            .unwrap()["alternatives"][0]["normalized_value"],
        21000
    );
    assert_eq!(
        lengths
            .iter()
            .find(|r| r["entity_scope_hint"] == "feature_lexical_context")
            .unwrap()["alternatives"][0]["normalized_value"],
        300000
    );
}

#[test]
fn scoped_construction_and_access_counts_are_distinct_not_geometry() {
    let text="The gallery has four concrete portico frames. Six storeys below the roof terrace. Two interior streets. Each interior street serves three floors.";
    let r = run(&request(vec![source(
        "fixture", text, "dot", "historic", "nominal",
    )]))
    .unwrap();
    let rows = r["observations"].as_array().unwrap();
    for (role, val, scope) in [
        (
            "portal_frame_count",
            4,
            "named_component_or_structural_lexical_role",
        ),
        (
            "storeys_below_terrace",
            6,
            "storeys_below_terrace_lexical_scope",
        ),
        ("interior_street_count", 2, "interior_street_lexical_scope"),
        (
            "floors_served_per_interior_street",
            3,
            "interior_street_service_lexical_scope",
        ),
    ] {
        let hits = rows
            .iter()
            .filter(|r| r["role"] == role)
            .collect::<Vec<_>>();
        assert_eq!(hits.len(), 1, "{r}");
        assert_eq!(hits[0]["normalized_value"], val);
        assert_eq!(hits[0]["entity_scope_hint"], scope);
    }
    assert!(!rows.iter().any(|r| r["role"] == "floor_count"));
    assert_eq!(r["values_not_survey_certified"], true);
    let invalid = run(&request(vec![source(
        "fixture",
        "There are 3.5 concrete portal frames.",
        "dot",
        "historic",
        "nominal",
    )]))
    .unwrap();
    assert!(!invalid["observations"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["role"] == "portal_frame_count"));
}

#[test]
fn negative_exponent_and_ambiguous_counts_never_become_positive() {
    for text in [
        "-4 concrete portal frames",
        "−4 concrete portal frames",
        "1e-4 concrete portal frames",
        "minus four concrete portal frames",
        "negative 4 concrete portal frames",
    ] {
        let r = run(&request(vec![source(
            "fixture", text, "dot", "historic", "nominal",
        )]))
        .unwrap();
        assert!(
            !r["observations"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["role"] == "portal_frame_count"),
            "{text}: {r}"
        );
    }
    for (text, expected) in [
        ("four concrete portal frames", 4),
        ("twenty-one concrete portal frames", 21),
    ] {
        let r = run(&request(vec![source(
            "fixture", text, "dot", "historic", "nominal",
        )]))
        .unwrap();
        assert!(
            r["observations"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["role"] == "portal_frame_count" && v["normalized_value"] == expected),
            "{text}: {r}"
        );
    }
}

#[test]
fn signed_exponential_and_fractional_dimension_tails_are_not_positive_measures() {
    for text in [
        "Building −4 m high.",
        "Building - 4 m long.",
        "Building 1e−4 m wide.",
        "Building 1e - 4 m long.",
        "Building 1 × 10 ^ 4 m long.",
        "Building 1/2 m long.",
        "Building 1 / 2 m wide.",
        "Building minus 4 m high.",
        "Building 1:4 m long.",
        "Building 1 . 5 m wide.",
        "建筑−4米高。",
        "建筑负 4米高。",
        "Building 3 to 4 m long.",
        "Building between 3 and 4 m long.",
        "Building between 3 m and 4 m long.",
    ] {
        let r = run(&request(vec![source("one", text, "dot", "epoch", "datum")])).unwrap();
        assert_eq!(r["observations"], json!([]), "{text}: {r}");
    }
    let t = "Building length: 4 m, 10 m wide, and 15 m high.";
    let r = run(&request(vec![source("one", t, "dot", "epoch", "datum")])).unwrap();
    assert_eq!(
        r["observations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["normalized_value"].as_i64().unwrap())
            .collect::<Vec<_>>(),
        [4000, 10000, 15000]
    );
}
