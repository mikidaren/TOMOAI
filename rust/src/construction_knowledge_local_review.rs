//! Quarantined host-local review, not construction knowledge ingestion.
//! Raw card bytes remain with their original holder; no source is fetched.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalSource {
    authors: Vec<String>,
    book_title: String,
    edition: String,
    year: Option<u16>,
    publisher: Option<String>,
    isbn: Option<String>,
    printed_page: String,
    pdf_page_index: Option<u32>,
    pdf_sha256: Option<String>,
    figure_detail_id: Option<String>,
    citation: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalVerification {
    probes: Vec<Probe>,
    geometric_limits: Vec<String>,
    qualified_review: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalCard {
    card_id: String,
    title: String,
    system: System,
    assembly_type: String,
    tags: Vec<String>,
    source: LocalSource,
    application: Application,
    components: Vec<Component>,
    relations: Vec<Relation>,
    modeling_strategy: Strategy,
    verification: LocalVerification,
    limitations: Vec<String>,
}
#[derive(Debug, Serialize)]
pub struct LocalReviewReceipt {
    schema: &'static str,
    sha256: String,
    source_bytes: usize,
    cards: usize,
    books: usize,
    components: usize,
    relations: usize,
    exact_value_quantities: usize,
    unspecified_quantities: usize,
    textual_page_citations: usize,
    textual_verification_notes: usize,
    degenerate_typical_range_lines: Vec<usize>,
    application_material_unspecified_cards: usize,
    rights_status: &'static str,
    formal_library_admitted: bool,
    rights_verified: bool,
    source_publication_verified: bool,
    model_egress_authorized: bool,
    execution_authorized: bool,
}

fn projected(c: LocalCard) -> KnowledgeCard {
    let s = c.source;
    KnowledgeCard {
        card_id: c.card_id,
        title: c.title,
        system: c.system,
        assembly_type: c.assembly_type,
        tags: c.tags,
        source: Source {
            authors: s.authors,
            book_title: s.book_title,
            edition: s.edition,
            year: s.year,
            publisher: s.publisher,
            isbn: s.isbn,
            printed_page: s.printed_page,
            pdf_page_index: s.pdf_page_index,
            pdf_sha256: s.pdf_sha256,
            figure_detail_id: s.figure_detail_id,
            citation: Some(s.citation),
            rights_status: Rights::LocalReviewUnknown,
        },
        application: c.application,
        components: c.components,
        relations: c.relations,
        modeling_strategy: c.modeling_strategy,
        verification: Verification {
            probes: c.verification.probes,
            geometric_limits: vec![],
            qualified_review: c.verification.qualified_review,
        },
        limitations: c.limitations,
    }
}

/// Host supplies exact original bytes and independently selected pin.
/// Returns only aggregate local diagnostics; no library, retrieval handles,
/// model-readable card text, URLs, or mutable state are produced.
pub fn review_local_cards(data: &[u8], expected_sha: &str) -> Result<LocalReviewReceipt> {
    if data.is_empty() || data.len() > MAX_LIBRARY_BYTES {
        return Err(cap("local knowledge review byte budget"));
    }
    if !sha(expected_sha) || hash(data) != expected_sha {
        return Err(Fault::new(
            ErrorCode::Stale,
            "local knowledge source byte pin mismatch",
        ));
    }
    let raw = std::str::from_utf8(data).map_err(|_| bad("UTF-8 JSONL required"))?;
    let mut out = LocalReviewReceipt {
        schema: "tomoai.construction-knowledge-local-review/1",
        sha256: expected_sha.into(),
        source_bytes: data.len(),
        cards: 0,
        books: 0,
        components: 0,
        relations: 0,
        exact_value_quantities: 0,
        unspecified_quantities: 0,
        textual_page_citations: 0,
        textual_verification_notes: 0,
        degenerate_typical_range_lines: vec![],
        application_material_unspecified_cards: 0,
        rights_status: "unknown_local_review_only",
        formal_library_admitted: false,
        rights_verified: false,
        source_publication_verified: false,
        model_egress_authorized: false,
        execution_authorized: false,
    };
    let (mut ids, mut books, mut identity) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    let mut physical = BTreeMap::new();
    for (i, line) in raw.lines().enumerate() {
        let nth = i + 1;
        if i >= MAX_CARDS || line.len() > MAX_LINE {
            return Err(cap("local knowledge card or line budget"));
        }
        let v = strict_json_bounded_depth(line.as_bytes(), MAX_LINE, 24)
            .map_err(|_| bad(format!("invalid strict JSONL row {nth}")))?;
        if !v.is_object()
            || !v["source"].is_object()
            || !v["application"].is_object()
            || !v["modeling_strategy"].is_object()
            || !v["verification"].is_object()
            || !named_array(&v, "components")
            || !named_array(&v, "relations")
            || !v["components"].as_array().is_some_and(|a| {
                a.iter().all(|x| {
                    named_array(x, "parameters")
                        && x["parameters"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .all(|p| p["quantity"].is_object())
                })
            })
            || !v["relations"].as_array().is_some_and(|a| {
                a.iter().all(|r| {
                    r.get("gap_or_offset")
                        .is_none_or(|g| g.is_null() || g.is_object())
                })
            })
        {
            return Err(bad(format!(
                "invalid named local card structure on row {nth}"
            )));
        }
        let c: LocalCard = serde_json::from_value(v)
            .map_err(|_| bad(format!("invalid local card field on row {nth}")))?;
        if !text_rows(&c.verification.geometric_limits, 1, 16, 256) {
            return Err(bad(format!(
                "bounded textual geometric-limit notes required on row {nth}"
            )));
        }
        out.textual_verification_notes += c.verification.geometric_limits.len();
        let checked = validate_profile(projected(c), true)
            .map_err(|e| bad(format!("local card row {nth}: {}", e.message)))?;
        let c = &checked.card;
        if c.application.materials.is_empty() {
            out.application_material_unspecified_cards += 1;
        }
        let s = &c.source;
        let book = book_key(s);
        let detail = json!([
            book,
            norm(&s.printed_page),
            s.figure_detail_id.as_deref().map(norm),
            checked.assembly,
            checked.roles
        ])
        .to_string();
        if !ids.insert(c.card_id.clone()) || !identity.insert(detail) {
            return Err(bad(format!("duplicate local card/detail on row {nth}")));
        }
        if let (Some(p), Some(n)) = (&s.pdf_sha256, s.pdf_page_index) {
            if physical
                .insert((p.clone(), norm(&s.printed_page)), n)
                .is_some_and(|old| old != n)
            {
                return Err(bad(format!(
                    "conflicting local PDF/folio metadata on row {nth}"
                )));
            }
        }
        let mut singleton = false;
        for q in c
            .components
            .iter()
            .flat_map(|p| p.parameters.iter().map(|p| &p.quantity))
            .chain(c.relations.iter().filter_map(|r| r.gap_or_offset.as_ref()))
        {
            match q {
                Quantity::Unspecified { .. } => out.unspecified_quantities += 1,
                Quantity::Value {
                    basis, canonical, ..
                } => {
                    out.exact_value_quantities += 1;
                    singleton |= *basis == Basis::TypicalRange && canonical[0] == canonical[1];
                }
            }
        }
        if singleton {
            out.degenerate_typical_range_lines.push(nth);
        }
        books.insert(book);
        out.cards += 1;
        out.textual_page_citations += 1;
        out.components += c.components.len();
        out.relations += c.relations.len();
    }
    out.books = books.len();
    Ok(out)
}

/// Host-local raw legacy inventory only; no semantic admission or search handles.
pub fn review_legacy_local_cards(data: &[u8], expected_sha: &str) -> Result<Value> {
    if data.is_empty() || data.len() > MAX_LIBRARY_BYTES {
        return Err(cap("legacy inventory byte budget"));
    }
    if !sha(expected_sha) || hash(data) != expected_sha {
        return Err(Fault::new(
            ErrorCode::Stale,
            "legacy knowledge source byte pin mismatch",
        ));
    }
    let raw = std::str::from_utf8(data).map_err(|_| bad("legacy UTF-8 JSONL required"))?;
    const CARD_FIELDS: &[&str] = &[
        "schema",
        "version",
        "card_id",
        "title",
        "system",
        "assembly_type",
        "tags",
        "source",
        "application",
        "components",
        "relations",
        "modeling_strategy",
        "verification",
        "limitations",
    ];
    const SOURCE_FIELDS: &[&str] = &[
        "authors",
        "book_title",
        "edition",
        "year",
        "publisher",
        "isbn",
        "printed_page",
        "pdf_page_index",
        "pdf_sha256",
        "figure_detail_id",
        "citation",
        "rights_status",
    ];
    let atom = |v: &Value| {
        v.is_null()
            || v.is_boolean()
            || v.is_number()
            || v.as_str()
                .is_some_and(|s| s.len() <= 1024 && !s.chars().any(char::is_control))
    };
    let state = |v: Option<&Value>| match v {
        None => "missing",
        Some(Value::Null) => "null",
        Some(Value::Array(a)) if a.is_empty() => "empty",
        Some(Value::Array(_)) => "present_unverified",
        Some(_) => "unrecognized_shape",
    };
    let mut ids = BTreeSet::new();
    let mut cards = Vec::new();
    for (i, record) in raw.split_inclusive('\n').enumerate() {
        let nth = i + 1;
        let line = record.strip_suffix('\n').unwrap_or(record);
        let line = line.strip_suffix('\r').unwrap_or(line);
        if i >= MAX_CARDS || line.len() > MAX_LINE {
            return Err(cap("legacy inventory row/line budget"));
        }
        let v = strict_json_bounded_depth(line.as_bytes(), MAX_LINE, 24)
            .map_err(|_| bad(format!("invalid strict legacy JSONL row {nth}")))?;
        let o = v
            .as_object()
            .ok_or_else(|| bad(format!("legacy row {nth} requires named object")))?;
        let card_id = o
            .get("card_id")
            .and_then(Value::as_str)
            .filter(|s| id(s))
            .ok_or_else(|| bad(format!("invalid legacy card id at row {nth}")))?;
        if !ids.insert(card_id.to_owned()) {
            return Err(bad(format!("duplicate legacy card id at row {nth}")));
        }
        let src = o.get("source").and_then(Value::as_object).ok_or_else(|| {
            bad(format!(
                "legacy source metadata object required at row {nth}"
            ))
        })?;
        if o.len() > 64 || src.len() > 32 || o.keys().chain(src.keys()).any(|k| !txt(k, 96)) {
            return Err(cap("legacy metadata field budget"));
        }
        for key in ["schema", "version"] {
            if o.get(key).is_some_and(|x| !atom(x)) {
                return Err(bad("unsupported legacy version metadata shape"));
            }
        }
        let mut source = serde_json::Map::new();
        let mut missing = Vec::new();
        let mut nulls = Vec::new();
        for &key in SOURCE_FIELDS {
            match src.get(key) {
                None => missing.push(key),
                Some(value) => {
                    if !(atom(value)
                        || (key == "authors"
                            && value
                                .as_array()
                                .is_some_and(|a| a.len() <= 32 && a.iter().all(atom))))
                    {
                        return Err(bad(format!(
                            "legacy source metadata exceeds supported shape at row {nth}"
                        )));
                    }
                    if value.is_null() {
                        nulls.push(key);
                    }
                    source.insert(key.to_owned(), value.clone());
                }
            }
        }
        let unknown_source = src
            .keys()
            .filter(|k| !SOURCE_FIELDS.contains(&k.as_str()))
            .cloned()
            .collect::<Vec<_>>();
        let unknown_card = o
            .keys()
            .filter(|k| !CARD_FIELDS.contains(&k.as_str()))
            .cloned()
            .collect::<Vec<_>>();
        let no_geom = state(
            v.get("verification")
                .and_then(|x| x.get("geometric_limits")),
        );
        let no_order = state(
            v.get("modeling_strategy")
                .and_then(|x| x.get("construction_order")),
        );
        let mut unspecified_quantities = 0usize;
        if let Some(components) = v["components"].as_array() {
            for c in components {
                if let Some(ps) = c["parameters"].as_array() {
                    unspecified_quantities += ps
                        .iter()
                        .filter(|p| p["quantity"]["state"] == "unspecified")
                        .count();
                }
            }
        }
        if let Some(relations) = v["relations"].as_array() {
            unspecified_quantities += relations
                .iter()
                .filter(|r| r["gap_or_offset"]["state"] == "unspecified")
                .count();
        }
        cards.push(json!({
            "row_1based":nth,"raw_record_sha256":hash(record.as_bytes()),"card_id":card_id,
            "declared_schema":o.get("schema"),"declared_version":o.get("version"),
            "has_declared_schema":o.contains_key("schema"),"has_declared_version":o.contains_key("version"),
            "source":source,"source_missing_fields":missing,"source_null_fields":nulls,
            "unknown_card_fields":unknown_card,"unknown_source_fields":unknown_source,
            "omissions":{"construction_order":no_order,"geometric_limits":no_geom,
                "application_materials":state(v.get("application").and_then(|x|x.get("materials"))),
                "components":state(o.get("components")),"relations":state(o.get("relations")),
                "declared_unspecified_quantity_count":unspecified_quantities},
            "card_semantics_verified":false,"source_publication_verified":false,"rights_verified":false
        }));
    }
    Ok(json!({
        "schema":"tomoai.construction-knowledge-legacy-local-inventory/1",
        "state":"raw_metadata_only","sha256":expected_sha,"source_bytes":data.len(),
        "card_count":cards.len(),"cards":cards,"card_semantics_verified":false,
        "source_publication_verified":false,"dimension_truth_verified":false,"rights_verified":false,
        "formal_library_admitted":false,"search_index_authorized":false,"model_egress_authorized":false,
        "execution_authorized":false,"project_write_authorized":false
    }))
}
