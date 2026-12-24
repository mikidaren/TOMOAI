//! Local operator search hint contract against actual bilingual source labels.
//! Mappings below are synthetic test hints, not claimed translations.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
use tomoai_core::construction_knowledge::catalog::{
    alias_search::{AliasSearch, ALIAS_SCHEMA},
    local_mcp::{LocalCatalogTools, SEARCH_TOOL},
    LocalCatalog, PinnedBatch,
};
fn digest(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let parent = std::env::temp_dir().canonicalize().unwrap();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        for _ in 0..128 {
            let p = parent.join(format!(
                "tomoai-alias-test-{}-{stamp}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match std::fs::create_dir(&p) {
                Ok(()) => return Self(p),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("cannot allocate unique alias test scratch: {e}"),
            }
        }
        panic!("alias test scratch collision budget exhausted")
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        if self.0.is_absolute()
            && std::fs::symlink_metadata(&self.0)
                .is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
            && std::fs::canonicalize(&self.0).is_ok_and(|p| p == self.0)
        {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
#[test]
fn explicitly_pinned_operator_hints_search_actual_labels_without_translation_or_scope_growth() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("knowledge/cards/Architects Data/cards-01.jsonl");
    let b = std::fs::read(source).unwrap();
    let bh = digest(&b);
    let c = LocalCatalog::from_pinned_batches(&[PinnedBatch {
        bytes: &b,
        sha256: &bh,
    }])
    .unwrap();
    let rows = b
        .split(|v| *v == b'\n')
        .filter(|v| !v.is_empty())
        .map(|v| serde_json::from_slice::<Value>(v).unwrap())
        .collect::<Vec<_>>();
    let (alias_card, target) = rows
        .iter()
        .find_map(|v| {
            v["tags"]
                .as_array()
                .unwrap()
                .iter()
                .find_map(|t| t.as_str().filter(|s| !s.is_ascii()))
                .map(|t| (v, t))
        })
        .unwrap();
    let (exact_card, query) = rows
        .iter()
        .filter(|v| {
            v["card_id"] != alias_card["card_id"]
                && !v["tags"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|t| norm(t.as_str().unwrap()) == norm(target))
        })
        .find_map(|v| {
            v["tags"]
                .as_array()
                .unwrap()
                .iter()
                .find_map(|t| {
                    t.as_str().filter(|s| {
                        s.is_ascii()
                            && !alias_card["tags"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .any(|t| norm(t.as_str().unwrap()) == norm(s))
                    })
                })
                .map(|t| (v, t))
        })
        .unwrap();
    let aid = alias_card["card_id"].as_str().unwrap().to_owned();
    let eid = exact_card["card_id"].as_str().unwrap().to_owned();
    let visible = vec![aid.clone(), eid.clone()];
    let ch = digest(&serde_json::to_vec(&c.receipt()).unwrap());
    let synthetic = "operator test-only hint 20261224";
    let h = json!({"schema":ALIAS_SCHEMA,"origin":"operator_declared_search_hints","catalog_receipt_sha256":ch,"aliases":[{"query":query,"target_exact_tags":[target]},{"query":synthetic,"target_exact_tags":[query]}]});
    let raw = serde_json::to_vec(&h).unwrap();
    let pin = digest(&raw);
    let scratch = Scratch::new();
    let path = scratch.0.join("operator-hints.json");
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap()
        .write_all(&raw)
        .unwrap();
    let search = AliasSearch::from_pinned_local_file(&c, &visible, &path, &pin).unwrap();
    let r = search.search(&[query.to_owned()], 8).unwrap();
    let hits = r["matches"].as_array().unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0]["card_id"], eid);
    assert_eq!(hits[0]["exact_term_count"], 1);
    assert_eq!(hits[1]["card_id"], aid);
    assert_eq!(hits[1]["alias_term_count"], 1);
    assert_eq!(hits[1]["card_title"], alias_card["title"]);
    assert_eq!(
        hits[1]["declared_source_book_title"],
        alias_card["source"]["book_title"]
    );
    assert_eq!(
        hits[1]["declared_printed_page"],
        alias_card["source"]["printed_page"]
    );
    assert_eq!(
        hits[1]["matches"][0]["matched_normalized_source_tags"],
        json!([norm(target)])
    );
    assert_eq!(hits[1]["detail_selection_authorized"], false);
    assert_eq!(hits[1]["matches"][0]["alias_record_1based"], 1);
    for k in [
        "query_translation_performed",
        "semantic_equivalence_verified",
        "detail_selection_authorized",
        "source_publication_verified",
        "public_redistribution_authorized",
        "model_egress_authorized",
        "execution_authorized",
    ] {
        assert_eq!(r[k], false);
    }
    let source_target = search.search(&[target.to_owned()], 8).unwrap();
    assert_eq!(source_target["matches"].as_array().unwrap().len(), 1);
    assert_eq!(source_target["matches"][0]["card_id"], aid);
    assert_eq!(source_target["matches"][0]["exact_term_count"], 1);
    let one_hop = search.search(&[synthetic.to_owned()], 8).unwrap();
    assert_eq!(one_hop["matches"].as_array().unwrap().len(), 1);
    assert_eq!(one_hop["matches"][0]["card_id"], eid);
    let and = search
        .search(&[query.to_owned(), target.to_owned()], 8)
        .unwrap();
    assert_eq!(and["matches"].as_array().unwrap().len(), 1);
    assert_eq!(and["matches"][0]["card_id"], aid);
    let narrow = AliasSearch::from_pinned_hints(
        &c,
        &[eid.clone()],
        PinnedBatch {
            bytes: &raw,
            sha256: &pin,
        },
    )
    .unwrap();
    assert_eq!(
        narrow.search(&[query.to_owned()], 8).unwrap()["total_matches"],
        1
    );
    let old = LocalCatalogTools::new(&c, &visible, &[], &[])
        .unwrap()
        .call(
            SEARCH_TOOL,
            &serde_json::to_vec(&json!({"tags":[query],"limit":8})).unwrap(),
        )
        .unwrap();
    assert_eq!(old["matches"].as_array().unwrap().len(), 1);
    assert_eq!(old["matches"][0]["card_id"], eid);
    assert!(AliasSearch::from_pinned_local_file(&c, &visible, &path, &"0".repeat(64)).is_err());
    assert!(search.search(&[query.to_owned(), norm(query)], 8).is_err());
    let reject = |v: &Value| {
        let raw = serde_json::to_vec(v).unwrap();
        let pin = digest(&raw);
        assert!(AliasSearch::from_pinned_hints(
            &c,
            &visible,
            PinnedBatch {
                bytes: &raw,
                sha256: &pin
            }
        )
        .is_err());
    };
    let mut wrong = h.clone();
    wrong["catalog_receipt_sha256"] = json!("0".repeat(64));
    reject(&wrong);
    wrong = h.clone();
    wrong["origin"] = json!("verified_source_translation");
    reject(&wrong);
    wrong = h.clone();
    wrong["aliases"][0]["target_exact_tags"] = json!(["nonexistent test tag 20261224"]);
    reject(&wrong);
    wrong = h.clone();
    wrong["aliases"][0]["rights_verified"] = json!(true);
    reject(&wrong);
    wrong = h;
    wrong["aliases"][1]["query"] = json!(norm(query));
    reject(&wrong);
}
