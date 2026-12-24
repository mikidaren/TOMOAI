//! Structured, pinned local reference catalog. Unknown rights stay unknown.
//! This is not KnowledgeIndex, cannot create its handles, and is not a model
//! payload or an execution grant. Source bytes are never rewritten.
use super::*;
#[path = "construction_knowledge_catalog_alias.rs"]
pub mod alias_search;
#[path = "construction_knowledge_catalog_detail.rs"]
pub mod declared_review;
#[path = "construction_knowledge_catalog_host.rs"]
pub mod local_host;
#[path = "construction_knowledge_catalog_mcp.rs"]
pub mod local_mcp;
#[path = "construction_knowledge_catalog_native.rs"]
pub mod native_diagnostics;

pub const MAX_CATALOG_CARDS: usize = 4096;
pub const MAX_CATALOG_BYTES: usize = 32 * 1024 * 1024;
const MAX_BATCHES: usize = 256;
const MAX_MANIFEST: usize = 256 * 1024;
const MAX_MODEL: usize = 128 * 1024 * 1024;

#[derive(Clone, Copy)]
pub struct PinnedBatch<'a> {
    pub bytes: &'a [u8],
    pub sha256: &'a str,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CatalogSource {
    authors: Vec<String>,
    book_title: String,
    edition: Option<String>,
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
struct CatalogParameter {
    key: String,
    quantity: Value,
    interpretation: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogComponent {
    role: String,
    material: String,
    profile: String,
    parameters: Vec<CatalogParameter>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogVerification {
    probes: Vec<Probe>,
    geometric_limits: Vec<String>,
    qualified_review: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogCard {
    card_id: String,
    title: String,
    system: System,
    assembly_type: String,
    tags: Vec<String>,
    source: CatalogSource,
    application: Application,
    components: Vec<CatalogComponent>,
    relations: Vec<Relation>,
    modeling_strategy: Strategy,
    verification: CatalogVerification,
    limitations: Vec<String>,
}
struct Entry {
    card: CatalogCard,
    exact_source: Value,
    batch_sha256: String,
    row_sha256: String,
    row_1based: usize,
    qualified_parameters: usize,
    degenerate_ranges: usize,
    unresolved_alternate_scopes: usize,
}
/// Local host-only index. No Deserialize/Serialize; independently pin the
/// original batch bytes each time it is rebuilt.
pub struct LocalCatalog {
    entries: BTreeMap<String, Entry>,
    batches: BTreeSet<String>,
}

fn cap_text(xs: &[String], min: usize, max: usize) -> bool {
    text_rows(xs, min, max, 512)
}
fn check_pin(bytes: &[u8], pin: &str, max: usize) -> Result<()> {
    if bytes.is_empty() || bytes.len() > max {
        return Err(cap("local catalog byte budget"));
    }
    if !sha(pin) || hash(bytes) != pin {
        return Err(Fault::new(
            ErrorCode::Stale,
            "local catalog byte pin differs",
        ));
    }
    Ok(())
}
fn local_fraction(s: &str) -> Option<(i128, i128)> {
    if s.len() > 32 {
        return None;
    }
    let (sign, body) = s.strip_prefix('-').map_or((1, s), |v| (-1, v));
    if let Some((whole, proper)) = body.split_once(' ') {
        let (n, d) = proper.split_once('/')?;
        let (w, n, d) = (unsigned(whole)?, unsigned(n)?, unsigned(d)?);
        if d == 0 || n == 0 || n >= d {
            return None;
        }
        return Some((sign * w.checked_mul(d)?.checked_add(n)?, d));
    }
    fraction(s)
}
fn exact_local_quantity(q: &Quantity) -> bool {
    match q {
        Quantity::Unspecified { .. } => q.valid_profile(true),
        Quantity::Value {
            original,
            original_unit,
            canonical,
            ..
        } => {
            canonical[0] <= canonical[1]
                && original.iter().zip(canonical).all(|(s, n)| {
                    n.unsigned_abs() <= 1_000_000_000_000
                        && local_fraction(s)
                            .and_then(|(a, b)| {
                                a.checked_mul(original_unit.um())
                                    .zip(i128::from(*n).checked_mul(b))
                            })
                            .is_some_and(|(a, b)| a == b)
                })
        }
    }
}
fn quantity(q: &Value) -> Result<(bool, bool)> {
    let mut v = q.clone();
    let m = v
        .as_object_mut()
        .ok_or_else(|| bad("named local quantity required"))?;
    let qualified = match m.remove("qualifier") {
        None => false,
        Some(v) if v == "inclusive-lower-bound" => true,
        Some(_) => return Err(bad("unsupported local quantity qualifier")),
    };
    let q: Quantity =
        serde_json::from_value(v).map_err(|_| bad("invalid local quantity fields"))?;
    if !exact_local_quantity(&q) {
        return Err(bad("local quantity exact unit equality failed"));
    }
    // The producer represents a lower bound by equal endpoints. It is not
    // an equality-valued measurement or a closed interval. Retain the qualifier
    // in the source record and exclude it from model/geometry authority.
    if qualified && !matches!(&q,Quantity::Value{canonical,..} if canonical[0]==canonical[1]) {
        return Err(bad("invalid local lower-bound quantity representation"));
    }
    let degenerate = matches!(&q,Quantity::Value{basis:Basis::TypicalRange,canonical,..} if canonical[0]==canonical[1]);
    Ok((qualified, degenerate))
}
fn read_card(v: Value, batch: &str, row_sha: &str, row: usize) -> Result<Entry> {
    // Explicit null and omitted metadata are not interchangeable legacy evidence.
    if ![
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
    ]
    .iter()
    .all(|k| v["source"].get(*k).is_some())
        || !v["relations"].as_array().is_some_and(|rows| {
            rows.iter().all(|r| {
                [
                    "from_role",
                    "to_role",
                    "kind",
                    "contact_face",
                    "datum",
                    "normal",
                    "connection_type",
                    "gap_or_offset",
                    "alternate_set",
                ]
                .iter()
                .all(|k| r.get(*k).is_some())
            })
        })
    {
        return Err(bad("missing explicit local source or relation field"));
    }
    let exact_source = v["source"].clone();
    let c: CatalogCard = serde_json::from_value(v)
        .map_err(|_| bad("unknown or invalid local catalog card field"))?;
    let s = &c.source;
    if !id(&c.card_id)
        || !txt(&c.title, 128)
        || term(&c.assembly_type).is_none()
        || !cap_text(&c.tags, 1, 16)
        || !cap_text(&c.limitations, 1, 8)
        || !text_rows(&s.authors, 1, 8, 100)
        || !txt(&s.book_title, 200)
        || s.edition.as_ref().is_some_and(|v| !locator(v, 512))
        || s.year.is_some_and(|v| !(1400..=2100).contains(&v))
        || s.publisher.as_ref().is_some_and(|v| !txt(v, 120))
        || s.isbn.as_ref().is_some_and(|v| !txt(v, 24) || !isbn(v))
        || !locator(&s.printed_page, 48)
        || !txt(&s.citation, 512)
        || s.pdf_page_index.is_some() != s.pdf_sha256.is_some()
        || s.pdf_page_index.is_some_and(|i| i >= 100_000)
        || s.pdf_sha256.as_deref().is_some_and(|v| !sha(v))
        || s.figure_detail_id.as_ref().is_some_and(|v| !txt(v, 64))
    {
        return Err(bad("invalid local catalog source or card identity"));
    }
    let a = &c.application;
    if !cap_text(&a.typologies, 1, 8)
        || !cap_text(&a.materials, 0, 8)
        || !txt(&a.orientation, 512)
        || !cap_text(&a.conditions, 1, 8)
        || !cap_text(&a.exclusions, 1, 8)
    {
        return Err(bad("invalid local catalog application"));
    }
    if !(1..=16).contains(&c.components.len()) || c.relations.len() > 32 {
        return Err(bad("invalid local catalog component count"));
    }
    let mut roles = BTreeSet::new();
    let mut qualified_parameters = 0;
    let mut degenerate_ranges = 0;
    for component in &c.components {
        if !id(&component.role)
            || !roles.insert(&component.role)
            || !txt(&component.material, 96)
            || !txt(&component.profile, 96)
            || component.parameters.len() > 16
        {
            return Err(bad("invalid local catalog component"));
        }
        let mut keys = BTreeSet::new();
        for p in &component.parameters {
            if !id(&p.key)
                || !keys.insert(&p.key)
                || p.interpretation.as_ref().is_some_and(|x| !txt(x, 512))
            {
                return Err(bad("invalid local catalog parameter key or interpretation"));
            }
            let (qualified, degenerate) = quantity(&p.quantity)?;
            qualified_parameters += usize::from(qualified);
            degenerate_ranges += usize::from(degenerate);
        }
    }
    let mut relation_ids = BTreeSet::new();
    for r in &c.relations {
        if r.from_role == r.to_role
            || !roles.contains(&r.from_role)
            || !roles.contains(&r.to_role)
            || !relation_ids.insert((&r.from_role, &r.to_role, r.kind, &r.alternate_set))
            || [&r.contact_face, &r.datum, &r.connection_type]
                .into_iter()
                .any(|v| v.as_ref().is_some_and(|v| !txt(v, 512)))
            // A legacy source may put an explanatory note here instead of an
            // identity key. Retain it as unresolved scope, not a variant key.
            || r.alternate_set.as_ref().is_some_and(|v| !txt(v,512))
            || r.normal
                .is_some_and(|p| p.iter().map(|x| u16::from(x.unsigned_abs())).sum::<u16>() != 1)
            || r.gap_or_offset
                .as_ref()
                .is_some_and(|q| !exact_local_quantity(q))
        {
            return Err(bad("invalid local catalog relation"));
        }
        degenerate_ranges += usize::from(
            matches!(&r.gap_or_offset,Some(Quantity::Value{basis:Basis::TypicalRange,canonical,..}) if canonical[0]==canonical[1]),
        );
    }
    let st = &c.modeling_strategy;
    let ver = &c.verification;
    if !(1..=10).contains(&st.operations.len())
        || !txt(&st.reuse, 512)
        || !cap_text(&st.construction_order, 0, 16)
        || st.construction_order.iter().any(|r| !roles.contains(r))
        || st.construction_order.iter().collect::<BTreeSet<_>>().len()
            != st.construction_order.len()
        || !cap_text(&st.inspection_views, 1, 8)
        || !(1..=12).contains(&ver.probes.len())
        || !cap_text(&ver.geometric_limits, 0, 16)
        || !cap_text(&ver.qualified_review, 1, 8)
    {
        return Err(bad(
            "invalid local catalog strategy or verification declarations",
        ));
    }
    let unresolved_alternate_scopes = c
        .relations
        .iter()
        .filter(|r| r.alternate_set.as_ref().is_some_and(|v| !id(v)))
        .count();
    Ok(Entry {
        card: c,
        exact_source,
        batch_sha256: batch.into(),
        row_sha256: row_sha.into(),
        row_1based: row,
        qualified_parameters,
        degenerate_ranges,
        unresolved_alternate_scopes,
    })
}
impl LocalCatalog {
    /// Rebuild a typed catalog from distinct pinned original volumes. It is
    /// independent of volume order, with global identity/folio conflicts refused.
    pub fn from_pinned_batches(input: &[PinnedBatch<'_>]) -> Result<Self> {
        if !(1..=MAX_BATCHES).contains(&input.len()) {
            return Err(cap("local catalog volume budget"));
        }
        let mut out = Self {
            entries: BTreeMap::new(),
            batches: BTreeSet::new(),
        };
        let mut total = 0usize;
        let mut detail = BTreeSet::new();
        let mut physical = BTreeMap::new();
        for b in input {
            check_pin(b.bytes, b.sha256, MAX_LIBRARY_BYTES)?;
            total = total
                .checked_add(b.bytes.len())
                .filter(|n| *n <= MAX_CATALOG_BYTES)
                .ok_or_else(|| cap("local catalog total byte budget"))?;
            if !out.batches.insert(b.sha256.into()) {
                return Err(bad("duplicate local catalog volume"));
            }
            let text = std::str::from_utf8(b.bytes)
                .map_err(|_| bad("local catalog UTF-8 JSONL required"))?;
            for (i, record) in text.split_inclusive('\n').enumerate() {
                if i >= MAX_CARDS || out.entries.len() >= MAX_CATALOG_CARDS {
                    return Err(cap("local catalog card budget"));
                }
                let line = record.strip_suffix('\n').unwrap_or(record);
                let line = line.strip_suffix('\r').unwrap_or(line);
                let v = strict_json_bounded_depth(line.as_bytes(), MAX_LINE, 24)
                    .map_err(|_| bad(format!("invalid local catalog JSONL row {}", i + 1)))?;
                let e = read_card(v, b.sha256, &hash(record.as_bytes()), i + 1)
                    .map_err(|e| bad(format!("local catalog row {}: {}", i + 1, e.message)))?;
                let c = &e.card;
                let s = &c.source;
                let roles = c
                    .components
                    .iter()
                    .map(|c| &c.role)
                    .collect::<BTreeSet<_>>();
                let key = json!([
                    s.authors.iter().map(|a| norm(a)).collect::<Vec<_>>(),
                    norm(&s.book_title),
                    s.edition.as_deref().map(norm),
                    s.year,
                    norm(&s.printed_page),
                    s.figure_detail_id.as_deref().map(norm),
                    norm(&c.assembly_type),
                    roles
                ])
                .to_string();
                if !detail.insert(key) {
                    return Err(bad("duplicate local catalog source detail"));
                }
                if let (Some(p), Some(n)) = (&s.pdf_sha256, s.pdf_page_index) {
                    if physical
                        .insert((p.clone(), norm(&s.printed_page)), n)
                        .is_some_and(|prior| prior != n)
                    {
                        return Err(bad("conflicting local catalog PDF page identity"));
                    }
                }
                if out.entries.insert(c.card_id.clone(), e).is_some() {
                    return Err(bad("duplicate local catalog card ID"));
                }
            }
        }
        if out.entries.is_empty() {
            return Err(bad("empty local catalog"));
        }
        Ok(out)
    }
    pub fn card_count(&self) -> usize {
        self.entries.len()
    }
    /// Deterministic source/row identity index; no quoted source text or model data.
    pub fn receipt(&self) -> Value {
        let rows=self.entries.iter().map(|(id,e)|json!({"card_id":id,"batch_sha256":e.batch_sha256,"raw_record_sha256":e.row_sha256,"row_1based":e.row_1based})).collect::<Vec<_>>();
        json!({"schema":"tomoai.construction-local-catalog/2","state":"structured_local_only","card_count":self.entries.len(),"volume_sha256":self.batches,"rows":rows,"rights_status":"unknown_local_review_only","public_redistribution_authorized":false,"model_egress_authorized":false,"execution_authorized":false,"formal_library_admitted":false})
    }
    /// Small deterministic migration report from the typed catalog only.
    pub fn migration_summary(&self) -> Value {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for e in self.entries.values() {
            let c = &e.card;
            for (key, n) in [
                ("edition_null", usize::from(c.source.edition.is_none())),
                ("year_null", usize::from(c.source.year.is_none())),
                ("publisher_null", usize::from(c.source.publisher.is_none())),
                ("isbn_null", usize::from(c.source.isbn.is_none())),
                (
                    "figure_null",
                    usize::from(c.source.figure_detail_id.is_none()),
                ),
                (
                    "pdf_page_null",
                    usize::from(c.source.pdf_page_index.is_none()),
                ),
                (
                    "application_materials_empty",
                    usize::from(c.application.materials.is_empty()),
                ),
                (
                    "construction_order_empty",
                    usize::from(c.modeling_strategy.construction_order.is_empty()),
                ),
                (
                    "geometric_limits_empty",
                    usize::from(c.verification.geometric_limits.is_empty()),
                ),
                (
                    "duplicate_raw_tag_count",
                    c.tags.len() - c.tags.iter().collect::<BTreeSet<_>>().len(),
                ),
                ("qualified_parameter_count", e.qualified_parameters),
                ("degenerate_typical_ranges", e.degenerate_ranges),
                ("unresolved_alternate_scopes", e.unresolved_alternate_scopes),
                (
                    "component_parameter_interpretation_count",
                    c.components
                        .iter()
                        .flat_map(|p| &p.parameters)
                        .filter(|p| p.interpretation.is_some())
                        .count(),
                ),
                (
                    "quantity_unspecified",
                    c.components
                        .iter()
                        .flat_map(|p| &p.parameters)
                        .filter(|p| p.quantity["state"] == "unspecified")
                        .count()
                        + c.relations
                            .iter()
                            .filter(|r| {
                                matches!(&r.gap_or_offset, Some(Quantity::Unspecified { .. }))
                            })
                            .count(),
                ),
                (
                    "relation_normal_null",
                    c.relations.iter().filter(|r| r.normal.is_none()).count(),
                ),
                (
                    "relation_contact_null",
                    c.relations
                        .iter()
                        .filter(|r| r.contact_face.is_none())
                        .count(),
                ),
                (
                    "relation_gap_null",
                    c.relations
                        .iter()
                        .filter(|r| r.gap_or_offset.is_none())
                        .count(),
                ),
            ] {
                *counts.entry(key).or_default() += n;
            }
        }
        let receipt = self.receipt();
        let pin = hash(&serde_json::to_vec(&receipt).expect("Value serialization"));
        json!({"schema":"tomoai.construction-local-catalog-migration/2","catalog_receipt_sha256":pin,"card_count":self.entries.len(),"volume_count":self.batches.len(),"declaration_counts":counts,"rights_unknown_cards":self.entries.len(),"source_publication_verified":false,"construction_sequence_verified":false,"formal_library_admitted":false,"public_redistribution_authorized":false,"model_egress_authorized":false,"execution_authorized":false})
    }
    /// Exact-ID lookup with only bounded local metadata and explicit missing declarations.
    /// Never pass the response to a model or mistake it for publication verification.
    pub fn lookup_card_id(&self, card_id: &str) -> Result<Value> {
        let e = self
            .entries
            .get(card_id)
            .ok_or_else(|| bad("unknown local catalog card ID"))?;
        let c = &e.card;
        let roles = c.components.iter().map(|x| &x.role).collect::<Vec<_>>();
        Ok(
            json!({"schema":"tomoai.construction-local-card/2","card_id":card_id,"batch_sha256":e.batch_sha256,"raw_record_sha256":e.row_sha256,"row_1based":e.row_1based,"system":c.system,"role_keys":roles,"edition_declared":c.source.edition.is_some(),"figure_declared":c.source.figure_detail_id.is_some(),"application_materials_declared":!c.application.materials.is_empty(),"construction_order_declared":!c.modeling_strategy.construction_order.is_empty(),"geometric_limits_declared":!c.verification.geometric_limits.is_empty(),"duplicate_raw_tag_count":c.tags.len()-c.tags.iter().collect::<BTreeSet<_>>().len(),"qualified_parameter_count":e.qualified_parameters,"degenerate_typical_ranges":e.degenerate_ranges,"unresolved_alternate_scopes":e.unresolved_alternate_scopes,"rights_status":"unknown_local_review_only","source_publication_verified":false,"construction_sequence_verified":false,"material_verified":false,"model_egress_authorized":false,"execution_authorized":false}),
        )
    }
    fn manifest_item<'a>(&self, m: &'a Value, card_id: &str) -> Result<(usize, &'a Value, usize)> {
        if m["schema"] != "tomoai.original-model-sidecar/1"
            || m.as_object().is_none_or(|o| {
                o.keys()
                    .any(|k| !matches!(k.as_str(), "schema" | "items" | "edition"))
            })
        {
            return Err(bad("unknown local model manifest fields"));
        }
        let items = m["items"]
            .as_array()
            .filter(|a| !a.is_empty() && a.len() <= MAX_CARDS)
            .ok_or_else(|| bad("bounded local model items required"))?;
        let mut ids = BTreeSet::new();
        let mut files = BTreeSet::new();
        let mut found = None;
        for (i, x) in items.iter().enumerate() {
            let key = x["card_id"]
                .as_str()
                .filter(|v| id(v))
                .ok_or_else(|| bad("invalid manifest card ID"))?;
            let c = self
                .entries
                .get(key)
                .ok_or_else(|| bad("manifest card absent from local catalog"))?;
            let file = x["model_file"]
                .as_str()
                .filter(|v| {
                    txt(v, 192)
                        && v.trim() == *v
                        && !v.starts_with('.')
                        && !v.contains(['/', '\\', ':'])
                        && v.ends_with(".3dm")
                })
                .ok_or_else(|| bad("invalid local model label"))?;
            let roles = x["role_layers"]
                .as_object()
                .filter(|m| !m.is_empty() && m.len() <= 16)
                .ok_or_else(|| bad("invalid declared role-layer mapping"))?;
            if !ids.insert(key)
                || !files.insert(file.to_lowercase())
                || x["source"] != c.exact_source
                || x["units"] != "mm"
                || !matches!(x["status"].as_str(), Some("partial" | "schematic"))
                || roles.iter().any(|(k, v)| {
                    !c.card.components.iter().any(|c| c.role == *k)
                        || !v.as_str().is_some_and(|v| txt(v, 192))
                })
            {
                return Err(bad(
                    "local model manifest card/source/role identity differs",
                ));
            }
            let v = &x["verification"];
            if !v["sha256"].as_str().is_some_and(sha)
                || !v["bytes"]
                    .as_u64()
                    .is_some_and(|n| n > 0 && n <= MAX_MODEL as u64)
                || !v["objects"].as_u64().is_some_and(|n| n <= 1_000_000)
                || !v["readback"].is_boolean()
            {
                return Err(bad("invalid declared local model identity"));
            }
            if key == card_id {
                found = Some((i, x));
            }
        }
        let (i, x) = found.ok_or_else(|| bad("selected card absent from model manifest"))?;
        Ok((i, x, items.len()))
    }
    /// The host locates a selected asset by a strictly validated declaration
    /// in one independently pinned manifest. This is not a path or actual-byte
    /// proof. The caller must choose and verify local bytes with bind_model.
    pub fn locate_declared_model(&self, card_id: &str, manifest: PinnedBatch<'_>) -> Result<Value> {
        check_pin(manifest.bytes, manifest.sha256, MAX_MANIFEST)?;
        let m = strict_json_bounded_depth(manifest.bytes, MAX_MANIFEST, 32)
            .map_err(|_| bad("invalid local legacy model manifest"))?;
        let (i, x, count) = self.manifest_item(&m, card_id)?;
        Ok(
            json!({"schema":"tomoai.construction-local-model-locator/2","card_id":card_id,"original_manifest_sha256":manifest.sha256,"original_manifest_item_1based":i+1,"manifest_item_count":count,"model_label":x["model_file"],"producer_declared_model_sha256":x["verification"]["sha256"],"producer_declared_model_bytes":x["verification"]["bytes"],"actual_model_bytes_verified":false,"native_readback_verified":false,"model_egress_authorized":false,"execution_authorized":false}),
        )
    }
    /// Bind one actual selected model to the exact card/source declaration. A
    /// producer's heterogeneous verification fields are NOT independent proof.
    /// The original manifest is never rewritten into fabricated v1 values.
    pub fn bind_model(
        &self,
        card_id: &str,
        manifest: PinnedBatch<'_>,
        asset: PinnedBatch<'_>,
    ) -> Result<Value> {
        check_pin(manifest.bytes, manifest.sha256, MAX_MANIFEST)?;
        check_pin(asset.bytes, asset.sha256, MAX_MODEL)?;
        let m = strict_json_bounded_depth(manifest.bytes, MAX_MANIFEST, 32)
            .map_err(|_| bad("invalid local legacy model manifest"))?;
        let (i, x, count) = self.manifest_item(&m, card_id)?;
        if x["verification"]["sha256"] != asset.sha256
            || x["verification"]["bytes"] != asset.bytes.len()
        {
            return Err(Fault::new(
                ErrorCode::Stale,
                "selected model byte identity differs",
            ));
        }
        let e = &self.entries[card_id];
        Ok(
            json!({"schema":"tomoai.construction-local-model-binding/2","state":"declared_identity_and_selected_model_bytes_matched","card_id":card_id,"card_batch_sha256":e.batch_sha256,"card_raw_record_sha256":e.row_sha256,"card_row_1based":e.row_1based,"original_manifest_sha256":manifest.sha256,"original_manifest_item_1based":i+1,"manifest_item_count":count,"model_label":x["model_file"],"selected_model_sha256":asset.sha256,"selected_model_bytes":asset.bytes.len(),"declared_scope":x["status"],"declared_role_layers":x["role_layers"],"producer_declared_objects":x["verification"]["objects"],"producer_declared_readback":x["verification"]["readback"],"preview_verified":false,"role_geometry_verified":false,"native_readback_verified":false,"geometry_imported":false,"rights_status":"unknown_local_review_only","public_redistribution_authorized":false,"execution_authorized":false,"model_egress_authorized":false}),
        )
    }
}
