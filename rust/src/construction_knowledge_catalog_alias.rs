//! Operator-declared, one-hop search hints for local multilingual source tags.
//! No translation, corpus-induced synonyms, external model call or semantic
//! equivalence. Original exact search stays unchanged.
use super::*;
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
};

pub const ALIAS_SCHEMA: &str = "tomoai.construction-local-tag-alias-hints/1";
const MAX_ALIAS_BYTES: usize = 128 * 1024;
const MAX_ALIASES: usize = 256;
const MAX_TERMS: usize = 8;
const MAX_RESULTS: usize = 32;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hints {
    schema: String,
    origin: String,
    catalog_receipt_sha256: String,
    aliases: Vec<Hint>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hint {
    query: String,
    target_exact_tags: Vec<String>,
}

/// Independent pinned, host-local search scope. Holds an index of only the
/// explicitly visible source tag sets; no hidden card can become a candidate.
struct VisibleCard {
    tags: BTreeSet<String>,
    title: String,
    book_title: String,
    printed_page: String,
    raw_record_sha256: String,
    batch_sha256: String,
}
pub struct AliasSearch {
    visible_tags: BTreeMap<String, VisibleCard>,
    hints: BTreeMap<String, (usize, BTreeSet<String>)>,
    alias_sha256: String,
    catalog_receipt_sha256: String,
    excluded_visible_source_tag_count: usize,
}
fn normalized(s: &str) -> Option<String> {
    if !txt(s, 64) {
        return None;
    }
    let n = norm(s);
    txt(&n, 64).then_some(n)
}
impl AliasSearch {
    pub fn from_pinned_hints(
        catalog: &LocalCatalog,
        visible_card_ids: &[String],
        input: PinnedBatch<'_>,
    ) -> Result<Self> {
        check_pin(input.bytes, input.sha256, MAX_ALIAS_BYTES)?;
        if !(1..=MAX_CATALOG_CARDS).contains(&visible_card_ids.len()) {
            return Err(cap("explicit bounded local alias visibility required"));
        }
        let pinned_receipt =
            hash(&serde_json::to_vec(&catalog.receipt()).expect("Value serialization"));
        let v = strict_json_bounded_depth(input.bytes, MAX_ALIAS_BYTES, 16)
            .map_err(|_| bad("strict local alias hint document required"))?;
        let a: Hints = serde_json::from_value(v)
            .map_err(|_| bad("unknown or invalid local alias hint field"))?;
        if a.schema != ALIAS_SCHEMA || a.origin != "operator_declared_search_hints" {
            return Err(bad(
                "unsupported local operator alias hint schema or origin",
            ));
        }
        if a.aliases.len() > MAX_ALIASES {
            return Err(cap("local operator alias hint budget"));
        }
        if a.catalog_receipt_sha256 != pinned_receipt {
            return Err(Fault::new(
                ErrorCode::Stale,
                "local alias hint catalog identity differs",
            ));
        }
        let mut visible_tags = BTreeMap::new();
        let mut excluded_visible_source_tag_count = 0;
        for key in visible_card_ids {
            let c = catalog
                .entries
                .get(key)
                .ok_or_else(|| bad("host-visible alias card absent from catalog"))?;
            excluded_visible_source_tag_count += c
                .card
                .tags
                .iter()
                .filter(|s| normalized(s).is_none())
                .count();
            let visible = VisibleCard {
                tags: c.card.tags.iter().filter_map(|s| normalized(s)).collect(),
                title: c.card.title.clone(),
                book_title: c.card.source.book_title.clone(),
                printed_page: c.card.source.printed_page.clone(),
                raw_record_sha256: c.row_sha256.clone(),
                batch_sha256: c.batch_sha256.clone(),
            };
            if !id(key) || visible_tags.insert(key.clone(), visible).is_some() {
                return Err(bad("invalid or duplicate local alias card scope"));
            }
        }
        let all_tags = catalog
            .entries
            .values()
            .flat_map(|c| c.card.tags.iter().filter_map(|s| normalized(s)))
            .collect::<BTreeSet<_>>();
        let mut hints = BTreeMap::new();
        for (i, h) in a.aliases.iter().enumerate() {
            let query = normalized(&h.query).ok_or_else(|| bad("invalid local alias query tag"))?;
            if !(1..=MAX_TERMS).contains(&h.target_exact_tags.len()) {
                return Err(cap("local alias target count"));
            }
            let mut targets = BTreeSet::new();
            for target in &h.target_exact_tags {
                let target =
                    normalized(target).ok_or_else(|| bad("invalid local alias target tag"))?;
                if query == target || !all_tags.contains(&target) || !targets.insert(target) {
                    return Err(bad(
                        "local alias target must name a distinct exact existing source tag",
                    ));
                }
            }
            if hints.insert(query, (i + 1, targets)).is_some() {
                return Err(bad("duplicate normalized local alias query"));
            }
        }
        Ok(Self {
            visible_tags,
            hints,
            alias_sha256: input.sha256.into(),
            catalog_receipt_sha256: pinned_receipt,
            excluded_visible_source_tag_count,
        })
    }
    /// Explicit local host selection, not a tool argument. The file contains
    /// operator search hints only; never implies source/publication rights.
    pub fn from_pinned_local_file(
        catalog: &LocalCatalog,
        visible_card_ids: &[String],
        path: &Path,
        expected_sha: &str,
    ) -> Result<Self> {
        if !path.is_absolute()
            || !sha(expected_sha)
            || fs::canonicalize(path).map_err(|_| bad("local alias file unavailable"))? != path
        {
            return Err(bad("canonical absolute pinned local alias file required"));
        }
        let m = fs::symlink_metadata(path).map_err(|_| bad("local alias file unavailable"))?;
        if !m.is_file()
            || m.file_type().is_symlink()
            || m.len() == 0
            || m.len() > MAX_ALIAS_BYTES as u64
        {
            return Err(bad("local alias file type or budget"));
        }
        let f = File::open(path).map_err(|_| bad("local alias file unavailable"))?;
        let opened = f
            .metadata()
            .map_err(|_| bad("local alias file metadata unavailable"))?;
        if !opened.is_file() || opened.len() != m.len() {
            return Err(bad("local alias file changed"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if opened.ino() != m.ino() || opened.dev() != m.dev() {
                return Err(bad("local alias file identity changed"));
            }
        }
        let mut raw = Vec::new();
        f.take(MAX_ALIAS_BYTES as u64 + 1)
            .read_to_end(&mut raw)
            .map_err(|_| bad("local alias file read failed"))?;
        if raw.len() as u64 != m.len() {
            return Err(bad("local alias file size changed"));
        }
        Self::from_pinned_hints(
            catalog,
            visible_card_ids,
            PinnedBatch {
                bytes: &raw,
                sha256: expected_sha,
            },
        )
    }
    /// AND across the user's distinct query terms, OR only within one declared
    /// alias hint. Existing exact matches always outrank alias-only matches.
    /// One hop only; no dictionary chaining, reverse inference or translation.
    pub fn search(&self, query: &[String], limit: usize) -> Result<Value> {
        if !(1..=MAX_TERMS).contains(&query.len()) || !(1..=MAX_RESULTS).contains(&limit) {
            return Err(cap("bounded local alias query required"));
        }
        let mut wanted = Vec::new();
        let mut seen = BTreeSet::new();
        for t in query {
            let q = normalized(t).ok_or_else(|| bad("invalid local alias query term"))?;
            if !seen.insert(q.clone()) {
                return Err(bad("duplicate normalized local alias query term"));
            }
            wanted.push(q);
        }
        let mut hits = Vec::new();
        for (key, card) in &self.visible_tags {
            let tags = &card.tags;
            let mut exact = 0usize;
            let mut alias = 0usize;
            let mut matched = Vec::new();
            for (i, q) in wanted.iter().enumerate() {
                if tags.contains(q) {
                    exact += 1;
                    matched.push(json!({"query_index":i,"match_kind":"exact_source_tag","matched_normalized_source_tags":[q]}));
                } else if let Some((ordinal, targets)) = self.hints.get(q) {
                    let matching = targets.intersection(tags).collect::<Vec<_>>();
                    let count = matching.len();
                    if count == 0 {
                        break;
                    }
                    alias += 1;
                    matched.push(json!({"query_index":i,"match_kind":"operator_declared_alias_hint","alias_record_1based":ordinal,"matched_target_count":count,"matched_normalized_source_tags":matching}));
                } else {
                    break;
                }
            }
            if exact + alias == wanted.len() {
                hits.push((exact,key,json!({"card_id":key,"card_title":card.title,"declared_source_book_title":card.book_title,"declared_printed_page":card.printed_page,"raw_record_sha256":card.raw_record_sha256,"batch_sha256":card.batch_sha256,"exact_term_count":exact,"alias_term_count":alias,"matches":matched,"detail_selection_authorized":false})));
            }
        }
        hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        let total = hits.len();
        let matches = hits
            .into_iter()
            .take(limit)
            .map(|(_, _, v)| v)
            .collect::<Vec<_>>();
        Ok(
            json!({"schema":"tomoai.construction-local-alias-search/1","state":"local_search_hints_only","catalog_receipt_sha256":self.catalog_receipt_sha256,"operator_alias_sha256":self.alias_sha256,"matches":matches,"total_matches":total,"truncated":total>limit,"excluded_visible_source_tag_count":self.excluded_visible_source_tag_count,"reverse_alias_inferred":false,"query_translation_performed":false,"semantic_equivalence_verified":false,"detail_selection_authorized":false,"source_publication_verified":false,"rights_status":"unknown_local_review_only","public_redistribution_authorized":false,"model_egress_authorized":false,"execution_authorized":false}),
        )
    }
}
