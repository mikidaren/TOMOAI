//! Read real repository card files through the bounded legacy reader. Inventory
//! is deliberately not validation of architectural claims or authority to use them.
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};
use tomoai_core::construction_knowledge::local_review::{
    review_legacy_local_cards, review_local_cards,
};

fn sha(raw: &[u8]) -> String {
    Sha256::digest(raw)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let ty = entry.file_type().unwrap();
        if ty.is_dir() {
            files(&entry.path(), out);
        } else if ty.is_file() && entry.path().extension().is_some_and(|e| e == "jsonl") {
            out.push(entry.path());
        }
    }
}

#[test]
fn repository_legacy_cards_read_without_semantic_or_execution_admission() {
    let mut paths = Vec::new();
    files(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("knowledge/cards"),
        &mut paths,
    );
    paths.sort();
    assert!(paths.len() >= 20);
    let mut all_ids = BTreeSet::new();
    let mut strict_ok = 0;
    let mut strict_refused = 0;
    for path in &paths {
        let raw = fs::read(path).unwrap();
        let pin = sha(&raw);
        let receipt = review_legacy_local_cards(&raw, &pin).unwrap_or_else(|e| {
            panic!(
                "legacy inventory failed for {}: {}",
                path.display(),
                e.message
            )
        });
        assert_eq!(receipt["state"], "raw_metadata_only");
        assert_eq!(receipt["sha256"], pin);
        for key in [
            "card_semantics_verified",
            "dimension_truth_verified",
            "source_publication_verified",
            "formal_library_admitted",
            "rights_verified",
            "search_index_authorized",
            "model_egress_authorized",
            "execution_authorized",
            "project_write_authorized",
        ] {
            assert_eq!(receipt[key], false);
        }
        let rows = receipt["cards"].as_array().unwrap();
        let records = raw.split_inclusive(|b| *b == b'\n').collect::<Vec<_>>();
        assert_eq!(rows.len(), records.len());
        assert_eq!(receipt["card_count"], records.len());
        for (idx, (row, raw_record)) in rows.iter().zip(records).enumerate() {
            let original: Value = serde_json::from_slice(raw_record).unwrap();
            let id = original["card_id"].as_str().unwrap();
            assert!(
                all_ids.insert(id.to_owned()),
                "duplicate card id across books"
            );
            assert_eq!(row["row_1based"], idx + 1);
            assert_eq!(row["card_id"], id);
            assert_eq!(row["raw_record_sha256"], sha(raw_record));
            // All actual DOT3 source fields are preserved, including explicit null.
            assert_eq!(row["source"], original["source"]);
            assert_eq!(row["card_semantics_verified"], false);
            assert!(row.get("components").is_none());
        }
        match review_local_cards(&raw, &pin) {
            Ok(_) => strict_ok += 1,
            Err(_) => strict_refused += 1,
        }
        let mut tampered = raw.clone();
        tampered.push(b' ');
        assert!(review_legacy_local_cards(&tampered, &pin).is_err());
    }
    assert!(all_ids.len() >= 568);
    assert_eq!(strict_ok + strict_refused, paths.len());
    // Legacy inventory is independent of strict review, which still refuses
    // incompatible cards rather than quietly admitting them.
    assert!(strict_refused > 0);
    eprintln!("legacy inventory {} files / {} cards; unchanged strict review {strict_ok} accepted / {strict_refused} refused", paths.len(), all_ids.len());
}

#[test]
fn legacy_cannot_smuggle_execution_authority_or_duplicate_records() {
    let raw = br#"{"card_id":"one","source":{"book_title":"Synthetic","execution_authorized":true},"execution_authorized":true,"modeling_strategy":{"construction_order":[]},"verification":{"geometric_limits":[]}}"#;
    let pin = sha(raw);
    let receipt = review_legacy_local_cards(raw, &pin).unwrap();
    assert_eq!(receipt["execution_authorized"], false);
    assert_eq!(
        receipt["cards"][0]["unknown_card_fields"][0],
        "execution_authorized"
    );
    assert_eq!(
        receipt["cards"][0]["unknown_source_fields"][0],
        "execution_authorized"
    );
    assert!(receipt["cards"][0]["source"]
        .get("execution_authorized")
        .is_none());
    assert_eq!(
        receipt["cards"][0]["omissions"]["construction_order"],
        "empty"
    );
    let mut dup = raw.to_vec();
    dup.push(b'\n');
    dup.extend_from_slice(raw);
    assert!(review_legacy_local_cards(&dup, &sha(&dup)).is_err());
    let invalid = b"\xff";
    assert!(review_legacy_local_cards(invalid, &sha(invalid)).is_err());
}
