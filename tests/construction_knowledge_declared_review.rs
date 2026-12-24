use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;
use tomoai_core::construction_knowledge::catalog::{
    declared_review::LocalDeclaredReview,
    local_mcp::{LocalCatalogTools, SEARCH_TOOL},
    LocalCatalog, PinnedBatch,
};

fn digest(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn actual_batch(path: &str) -> (Vec<u8>, String) {
    let b = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("knowledge/cards")
            .join(path),
    )
    .unwrap();
    let h = digest(&b);
    (b, h)
}
fn row(raw: &[u8], key: &str) -> Value {
    raw.split(|b| *b == b'\n')
        .filter(|l| !l.is_empty())
        .map(|l| serde_json::from_slice::<Value>(l).unwrap())
        .find(|v| v["card_id"] == key)
        .unwrap()
}
fn no_authority(v: &Value) {
    for k in [
        "source_publication_verified",
        "source_measurement_verified",
        "construction_sequence_verified",
        "geometry_verified",
        "public_redistribution_authorized",
        "model_egress_authorized",
        "execution_authorized",
    ] {
        assert_eq!(v[k], false, "{k}");
    }
}

#[test]
fn actual_local_multilingual_search_and_separate_detail_selection() {
    let a = actual_batch("Fundamentals of Building Construction/cards-01.jsonl");
    let b = actual_batch("Building Openings Construction Manual/cards-02.jsonl");
    let d = actual_batch("Architects Data/cards-01.jsonl");
    let unknown_batch = actual_batch("Constructing Architecture/cards-01.jsonl");
    let catalog = LocalCatalog::from_pinned_batches(&[
        PinnedBatch {
            bytes: &a.0,
            sha256: &a.1,
        },
        PinnedBatch {
            bytes: &b.0,
            sha256: &b.1,
        },
        PinnedBatch {
            bytes: &d.0,
            sha256: &d.1,
        },
        PinnedBatch {
            bytes: &unknown_batch.0,
            sha256: &unknown_batch.1,
        },
    ])
    .unwrap();
    let first = "fbc5-veneer-cavity";
    let bound = "bocm-eps-opening-three-sided-fire-band";
    let hidden = "neufert-cooktop-level-break";
    let visible = vec![first.into(), bound.into(), hidden.into()];
    let tools = LocalCatalogTools::new(&catalog, &visible, &[], &[]).unwrap();
    let actual = row(&d.0, hidden);
    let tag = actual["tags"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|t| t.as_str().filter(|s| !s.is_ascii()))
        .unwrap();
    let hit = tools
        .call(
            SEARCH_TOOL,
            &serde_json::to_vec(&json!({"tags":[tag],"limit":8})).unwrap(),
        )
        .unwrap();
    assert!(hit["matches"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v["card_id"] == hidden));
    assert_eq!(hit["model_egress_authorized"], false);
    // Visible search results alone confer no right to read detailed source data.
    let unknown_id = "ca-masonry-bed-tie";
    let review =
        LocalDeclaredReview::new(&catalog, &[first.into(), bound.into(), unknown_id.into()])
            .unwrap();
    assert!(review.review_declared_application(hidden).is_err());
    let known = row(&a.0, first);
    let p = row(&b.0, bound);
    let (role, param) = p["components"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|c| {
            c["parameters"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["quantity"].get("qualifier").is_some())
                .map(|p| (c["role"].as_str().unwrap(), p))
        })
        .unwrap();
    let key = param["key"].as_str().unwrap();
    let r = review.review_declared_parameter(bound, role, key).unwrap();
    assert_eq!(r["state"], "declared_inclusive_lower_bound");
    assert_eq!(r["quantity"], param["quantity"]);
    assert_eq!(r["project_parameter_value"], Value::Null);
    no_authority(&r);
    let missing = review
        .review_declared_parameter(bound, role, "not-declared")
        .unwrap();
    assert_eq!(missing["state"], "parameter_not_declared");
    assert_eq!(missing["quantity"], Value::Null);
    no_authority(&missing);
    let role_missing = review
        .review_declared_parameter(bound, "nonexistent-role", key)
        .unwrap();
    assert_eq!(role_missing["state"], "role_not_declared");
    assert_eq!(role_missing["quantity"], Value::Null);
    no_authority(&role_missing);
    assert!(review
        .review_declared_parameter(bound, "../../invalid", key)
        .is_err());
    let source_unknown = row(&unknown_batch.0, unknown_id);
    let (unknown_role, unknown_param) = source_unknown["components"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|c| {
            c["parameters"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["quantity"]["state"] == "unspecified")
                .map(|p| (c["role"].as_str().unwrap(), p))
        })
        .unwrap();
    let unknown = review
        .review_declared_parameter(
            unknown_id,
            unknown_role,
            unknown_param["key"].as_str().unwrap(),
        )
        .unwrap();
    assert_eq!(unknown["state"], "quantity_explicitly_unspecified");
    assert_eq!(unknown["quantity"], unknown_param["quantity"]);
    assert_eq!(unknown["project_parameter_value"], Value::Null);
    no_authority(&unknown);
    let alternate = known["relations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| !r["alternate_set"].is_null())
        .unwrap();
    let f = alternate["from_role"].as_str().unwrap();
    let t = alternate["to_role"].as_str().unwrap();
    let k = alternate["kind"].as_str().unwrap();
    let rel = review.review_declared_relationship(first, f, t, k).unwrap();
    assert_eq!(rel["relationship"], *alternate);
    assert_eq!(rel["alternate_scope"], "unresolved_note_not_identity");
    assert_eq!(rel["normal_declared"], false);
    assert_eq!(rel["normal_inferred"], false);
    assert_eq!(rel["support_verified"], false);
    no_authority(&rel);
    let app = review.review_declared_application(first).unwrap();
    assert_eq!(app["application"], known["application"]);
    assert_eq!(app["limitations"], known["limitations"]);
    assert_eq!(app["construction_order_declared"], false);
    no_authority(&app);
    assert!(review
        .review_declared_relationship(first, f, t, "structurally-safe")
        .is_err());
    assert!(LocalDeclaredReview::new(&catalog, &[first.into(), first.into()]).is_err());
    // Synthetic ambiguity mutation, never an original source assertion.
    let mut v = known.clone();
    let mut second = alternate.clone();
    second["alternate_set"] = json!("synthetic-test-alternative");
    v["relations"].as_array_mut().unwrap().push(second);
    let raw = serde_json::to_vec(&v).unwrap();
    let pin = digest(&raw);
    let mutated = LocalCatalog::from_pinned_batches(&[PinnedBatch {
        bytes: &raw,
        sha256: &pin,
    }])
    .unwrap();
    let local = LocalDeclaredReview::new(&mutated, &[first.into()]).unwrap();
    let amb = local.review_declared_relationship(first, f, t, k).unwrap();
    assert_eq!(amb["state"], "ambiguous_alternate_relationships");
    assert_eq!(amb["relationship"], Value::Null);
    assert_eq!(amb["match_count"], 2);
    no_authority(&amb);
}

#[test]
fn actual_beam_end_card_does_not_invent_section_or_verified_bearing() {
    let a = actual_batch("Building Structures/cards-01.jsonl");
    let catalog = LocalCatalog::from_pinned_batches(&[PinnedBatch {
        bytes: &a.0,
        sha256: &a.1,
    }])
    .unwrap();
    let id = "building-structures-coped-beam-end";
    let review = LocalDeclaredReview::new(&catalog, &[id.into()]).unwrap();
    let size = review
        .review_declared_parameter(id, "main-beam", "section-size")
        .unwrap();
    assert_eq!(size["state"], "quantity_explicitly_unspecified");
    assert_eq!(size["project_parameter_value"], Value::Null);
    assert_eq!(size["quantity"]["state"], "unspecified");
    no_authority(&size);
    let absent = review
        .review_declared_parameter(id, "framed-beam", "section-size")
        .unwrap();
    assert_eq!(absent["state"], "parameter_not_declared");
    assert_eq!(absent["quantity"], Value::Null);
    no_authority(&absent);
    let support = review
        .review_declared_relationship(id, "main-beam", "framed-beam", "support")
        .unwrap();
    assert_eq!(support["state"], "relationship_declared_only");
    assert_eq!(support["match_count"], 1);
    assert_eq!(
        support["relationship"]["gap_or_offset"]["state"],
        "unspecified"
    );
    assert_eq!(support["clearance_verified"], false);
    assert_eq!(support["normal_declared"], false);
    assert_eq!(support["support_verified"], false);
    assert_eq!(support["relationship"]["normal"], Value::Null);
    no_authority(&support);
    let reversed = review
        .review_declared_relationship(id, "framed-beam", "main-beam", "support")
        .unwrap();
    assert_eq!(reversed["state"], "relationship_not_declared");
    no_authority(&reversed);
}
