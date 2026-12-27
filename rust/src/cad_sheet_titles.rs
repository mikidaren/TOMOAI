//! Lexical read-only title/level candidates from actual native annotation rows.
//! Not title classification, floor schedule, role, measurement or registration.
use regex::Regex;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

fn digest(v: &Value) -> String {
    Sha256::digest(serde_json::to_vec(v).expect("actual source JSON"))
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
struct Vocabulary {
    roles: Vec<(&'static str, &'static str, Regex)>,
    levels: Vec<(&'static str, Regex)>,
}
impl Vocabulary {
    fn new() -> Self {
        // Literal local-language role terms, not drawing titles or dimensions.
        let roles = [
            ("plan", "zh", r"平面图|平面"),
            ("section", "zh", r"剖面图|剖面"),
            ("elevation", "zh", r"立面图|立面"),
            ("plan", "it", r"(?i)\bpiant[ae]\b"),
            ("section", "it", r"(?i)\bsezion[ei]\b"),
            ("elevation", "it", r"(?i)\bprospett[oi]\b"),
            ("plan", "en", r"(?i)\b(?:floor\s+plan|plan)\b"),
            ("section", "en", r"(?i)\bsection\b"),
            ("elevation", "en", r"(?i)\belevation\b"),
        ]
        .into_iter()
        .map(|(role, language, pattern)| {
            (
                role,
                language,
                Regex::new(pattern).expect("static generic role expression"),
            )
        })
        .collect();
        let levels=[
            ("zh",r"地下[一二三四五六七八九十百零〇两0-9]+[层樓楼]|第?[一二三四五六七八九十百零〇两0-9]+[层樓楼]|首层|首樓|底层|标准层|夹层|设备层|屋面|屋顶|地下室"),
            ("zh/en",r"(?i)\b(?:B[0-9]+|[0-9]+F)\b"),
            ("it",r"(?i)\b(?:piano\s+terra|(?:primo|secondo|terzo|quarto|quinto|sesto|settimo|ottavo|nono|decimo)\s+piano|piano\s+[0-9]+|seminterrato|interrato|copertura|sottotetto)\b"),
            ("en",r"(?i)\b(?:(?:ground|first|second|third|fourth|fifth|sixth|seventh|eighth|ninth|tenth)\s+floor|(?:level|floor)\s+[0-9]+|basement|roof|mezzanine)\b"),
        ].into_iter().map(|(language,pattern)|(language,Regex::new(pattern).expect("static generic level expression"))).collect();
        Self { roles, levels }
    }
    fn role_matches(&self, title: &str) -> Vec<Value> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for (role, language, pattern) in &self.roles {
            for m in pattern.find_iter(title) {
                let key = (*role, *language, m.as_str().to_lowercase());
                if seen.insert(key) {
                    out.push(json!({"role":role,"matched_text":m.as_str(),"language":language,"lexical_only":true}))
                }
            }
        }
        out
    }
    fn level_matches(&self, title: &str) -> Vec<Value> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for (language, pattern) in &self.levels {
            for m in pattern.find_iter(title) {
                if seen.insert(m.as_str().to_lowercase()) {
                    out.push(json!({"raw_level_label":m.as_str(),"language":language,"lexical_only":true}))
                }
            }
        }
        out
    }
}
/// All candidate rows are grounded in actual same-source native annotation
/// receipts. Repeated queries of one path/anchor deduplicate; same text at a
/// different actual handle path or anchor remains a separate occurrence.
pub(crate) fn extract_title_occurrences(pages: &[(u64, Value)]) -> Vec<Value> {
    let vocab = Vocabulary::new();
    let mut rows: BTreeMap<String, Value> = BTreeMap::new();
    for (receipt_id, page) in pages {
        if page["schema"] != "tomoai.cad-region-evidence/1"
            || page["kind"] != "source_evidence"
            || page["evidence_kind"] != "annotations"
        {
            continue;
        }
        let Some(source) = page["source_sha256"].as_str() else {
            continue;
        };
        let observation_sha256 = digest(page);
        for (i, row) in page["rows"].as_array().into_iter().flatten().enumerate() {
            let annotation = &row["decoded_annotation"];
            let Some(title) = annotation["decoded_display_text"].as_str() else {
                continue;
            };
            let roles = vocab.role_matches(title);
            if roles.is_empty() {
                continue;
            }
            let Some(path) = row["source_handle_path_hex"].as_array() else {
                continue;
            };
            if path.is_empty()
                || !path
                    .iter()
                    .all(|p| p.as_str().is_some_and(|s| !s.is_empty()))
            {
                continue;
            }
            let Ok(anchor): Result<[f64; 3], _> =
                serde_json::from_value(annotation["source_world_anchor"].clone())
            else {
                continue;
            };
            if !anchor.iter().all(|v| v.is_finite()) {
                continue;
            }
            let id = format!(
                "title-{}",
                digest(&json!([source, path, anchor.map(f64::to_bits)]))
            );
            let reference = json!({"receipt_id":receipt_id,"row_index":i+1,"observation_sha256":observation_sha256});
            if let Some(old) = rows.get_mut(&id) {
                let refs = old["duplicate_query_references"].as_array_mut().unwrap();
                if !refs.contains(&reference) {
                    refs.push(reference)
                }
                continue;
            }
            rows.insert(id.clone(),json!({"title_occurrence_id":id,"source_sha256":source,"raw_title":title,"source_handle_path_hex":path,"anchor_xyz":anchor,"source_region_xy":page["region_xy"],"source_local_annotation_height":annotation["source_local_height"],"source_dxf_class_name":row["source_dxf_class_name"],"source_layer":row["source_layer"],"receipt_id":receipt_id,"row_index":i+1,"observation_sha256":observation_sha256,"duplicate_query_references":[],"role_candidates":roles,"level_candidates":vocab.level_matches(title),"title_candidate_basis":"lexical_role_word_in_actual_located_annotation","semantic_title_verified":false,"role_verified":false,"level_verified":false,"measurement_verified":false}));
        }
    }
    // Repeated block-template text is a weak title signal, not a new
    // floor. Same raw text and actual nested leaf, distinct root occurrences,
    // and no lexical level hint are joint evidence. Preserve every raw row.
    let mut templates: BTreeMap<(String, String, String), BTreeSet<String>> = BTreeMap::new();
    fn template_key(v: &Value) -> Option<((String, String, String), String)> {
        if !v["level_candidates"].as_array()?.is_empty() {
            return None;
        }
        let path = v["source_handle_path_hex"].as_array()?;
        if path.len() < 2 {
            return None;
        }
        let root = path.first()?.as_str()?.to_owned();
        let leaf = path.last()?.as_str()?.to_owned();
        Some((
            (
                v["source_sha256"].as_str()?.into(),
                leaf,
                v["raw_title"].as_str()?.into(),
            ),
            root,
        ))
    }
    for v in rows.values() {
        if let Some((key, root)) = template_key(v) {
            templates.entry(key).or_default().insert(root);
        }
    }
    for v in rows.values_mut() {
        let distinct_roots = template_key(v)
            .and_then(|(key, _)| templates.get(&key).map(BTreeSet::len))
            .unwrap_or(0);
        let repeated = distinct_roots >= 3;
        let explicit_phrase = v["role_candidates"].as_array().is_some_and(|a| {
            a.iter().any(|r| {
                r["matched_text"].as_str().is_some_and(|m| {
                    m.contains('图') || m.contains('圖') || m.eq_ignore_ascii_case("floor plan")
                })
            })
        });
        let has_level = v["level_candidates"]
            .as_array()
            .is_some_and(|a| !a.is_empty());
        v["repeated_template_label"] = json!(repeated);
        v["repeated_template_distinct_root_count"] = json!(distinct_roots);
        v["title_hint_strength"] = json!(if repeated {
            "repeated_template_candidate"
        } else if explicit_phrase || has_level {
            "explicit_role_or_level_candidate"
        } else {
            "weak_lexical_candidate"
        });
        v["segmentation_title_guide_eligible"] = json!(!repeated);
    }
    rows.into_values().collect()
}
