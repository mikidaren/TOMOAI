//! Local construction-reference summaries only. Neither retrieval nor a citation grants execution.
#[path = "construction_knowledge_catalog.rs"]
pub mod catalog;
#[path = "construction_knowledge_local_review.rs"]
pub mod local_review;
use crate::{
    agent_loop::hash,
    request::strict_json_bounded_depth,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
pub const MAX_LIBRARY_BYTES: usize = 2 * 1024 * 1024;
const MAX_LINE: usize = 12 * 1024;
const MAX_CARDS: usize = 256;
const MAX_LOOKUPS: u8 = 16;
pub const MAX_SUMMARY_PREVIEW_BYTES: usize = 1500;
fn bad(s: impl Into<String>) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn cap(s: &str) -> Fault {
    Fault::new(ErrorCode::LimitExceeded, s)
}
fn txt(s: &str, n: usize) -> bool {
    !s.trim().is_empty() && s.len() <= n && !s.chars().any(char::is_control)
}
fn id(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn term(s: &str) -> Option<String> {
    (txt(s, 64)
        && s.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_')))
    .then(|| s.to_lowercase())
}
fn sha(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
fn text_rows(xs: &[String], min: usize, max: usize, n: usize) -> bool {
    (min..=max).contains(&xs.len()) && xs.iter().all(|s| txt(s, n))
}
fn terms(xs: &[String], min: usize, max: usize) -> Result<BTreeSet<String>> {
    if !(min..=max).contains(&xs.len()) {
        return Err(bad("invalid semantic term count"));
    }
    let mut out = BTreeSet::new();
    for x in xs {
        if !out.insert(term(x).ok_or_else(|| bad("invalid semantic term"))?) {
            return Err(bad("duplicate semantic term"));
        }
    }
    Ok(out)
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum System {
    Structure,
    Enclosure,
    Finish,
    Services,
}
#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Rights {
    LawfulAccessOriginalSummary,
    OpenLicenseOriginalSummary,
    PublicDomainOriginalSummary,
    PermissionOriginalSummary,
    // Deliberately not accepted or emitted by the formal serde codec.
    #[serde(skip)]
    LocalReviewUnknown,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Source {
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
    citation: Option<String>,
    rights_status: Rights,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Application {
    typologies: Vec<String>,
    materials: Vec<String>,
    orientation: String,
    conditions: Vec<String>,
    exclusions: Vec<String>,
}
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Basis {
    ObservedSourceExample,
    TypicalRange,
    DesignAssumption,
}
#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Unit {
    Um,
    Mm,
    Cm,
    M,
    In,
    Ft,
}
impl Unit {
    fn um(self) -> i128 {
        match self {
            Self::Um => 1,
            Self::Mm => 1000,
            Self::Cm => 10000,
            Self::M => 1000000,
            Self::In => 25400,
            Self::Ft => 304800,
        }
    }
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum CanonicalUnit {
    Um,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
enum Quantity {
    Unspecified {
        reason: String,
    },
    Value {
        basis: Basis,
        original: [String; 2],
        original_unit: Unit,
        canonical: [i64; 2],
        canonical_unit: CanonicalUnit,
    },
}
fn unsigned(s: &str) -> Option<i128> {
    (!s.is_empty() && s.len() <= 15 && s.bytes().all(|c| c.is_ascii_digit()))
        .then(|| s.parse::<i128>().ok())
        .flatten()
}
fn fraction(s: &str) -> Option<(i128, i128)> {
    if s.len() > 32 {
        return None;
    }
    let (sg, s) = s.strip_prefix('-').map_or((1, s), |v| (-1, v));
    if let Some((a, b)) = s.split_once('/') {
        let d = unsigned(b)?;
        return (d > 0).then_some((sg * unsigned(a)?, d));
    }
    if let Some((a, b)) = s.split_once('.') {
        let d = 10i128.checked_pow(u32::try_from(b.len()).ok()?)?;
        return Some((
            sg * (unsigned(a)?.checked_mul(d)?.checked_add(unsigned(b)?)?),
            d,
        ));
    }
    Some((sg * unsigned(s)?, 1))
}
impl Quantity {
    fn valid_profile(&self, local_review: bool) -> bool {
        match self {
            Self::Unspecified { reason } => txt(reason, 180),
            Self::Value {
                basis,
                original,
                original_unit,
                canonical,
                ..
            } => {
                (canonical[0] <= canonical[1])
                    && (local_review
                        || *basis != Basis::TypicalRange
                        || canonical[0] < canonical[1])
                    && original.iter().zip(canonical.iter()).all(|(s, n)| {
                        n.unsigned_abs() <= 1_000_000_000_000
                            && fraction(s).is_some_and(|(a, b)| {
                                a.checked_mul(original_unit.um())
                                    .zip(i128::from(*n).checked_mul(b))
                                    .is_some_and(|(x, y)| x == y)
                            })
                    })
            }
        }
    }
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Parameter {
    key: String,
    quantity: Quantity,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Component {
    role: String,
    material: String,
    profile: String,
    parameters: Vec<Parameter>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum RelationKind {
    Support,
    Attachment,
    Abutment,
    Clearance,
    Overlap,
    Unknown,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Relation {
    from_role: String,
    to_role: String,
    kind: RelationKind,
    contact_face: Option<String>,
    datum: Option<String>,
    normal: Option<[i8; 3]>,
    connection_type: Option<String>,
    gap_or_offset: Option<Quantity>,
    alternate_set: Option<String>,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Operation {
    Profile,
    Extrude,
    Sweep,
    ComposePrototype,
    PlaceOccurrence,
    BindMaterialSlot,
    BlueprintParameter,
    SectionInspection,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Strategy {
    operations: Vec<Operation>,
    reuse: String,
    construction_order: Vec<String>,
    inspection_views: Vec<String>,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Probe {
    BearingArea,
    InterfaceArea,
    SupportPath,
    Headroom,
    MaterialOrVoid,
    Intersections,
    Orientation,
    Section,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Verification {
    probes: Vec<Probe>,
    geometric_limits: Vec<Parameter>,
    qualified_review: Vec<String>,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KnowledgeCard {
    card_id: String,
    title: String,
    system: System,
    assembly_type: String,
    tags: Vec<String>,
    source: Source,
    application: Application,
    components: Vec<Component>,
    relations: Vec<Relation>,
    modeling_strategy: Strategy,
    verification: Verification,
    limitations: Vec<String>,
}
impl KnowledgeCard {
    pub fn id(&self) -> &str {
        &self.card_id
    }
    /// Exact component-role key, not a normalized search term or an inferred role.
    pub(crate) fn has_component_role(&self, key: &str) -> bool {
        self.components
            .iter()
            .any(|component| component.role == key)
    }
}
fn citation(s: &str) -> bool {
    if !txt(s, 320)
        || !s.is_ascii()
        || s.bytes()
            .any(|b| b.is_ascii_whitespace() || matches!(b, b'\\' | b'<' | b'>' | b'?' | b'@'))
    {
        return false;
    }
    if let Some(v) = s.strip_prefix("doi:10.") {
        return v.split_once('/').is_some_and(|(n, path)| {
            (4..=9).contains(&n.len()) && n.bytes().all(|c| c.is_ascii_digit()) && !path.is_empty()
        });
    }
    let Some(x) = s.strip_prefix("https://") else {
        return false;
    };
    let h = x.split(['/', '#']).next().unwrap_or("");
    h.contains('.')
        && h.split('.')
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
}
fn isbn(s: &str) -> bool {
    let d = s.bytes().filter(|b| *b != b'-').collect::<Vec<_>>();
    if d.len() == 13 && d.iter().all(u8::is_ascii_digit) {
        if !d.starts_with(b"978") && !d.starts_with(b"979") {
            return false;
        }
        return d
            .iter()
            .enumerate()
            .map(|(i, b)| u32::from(*b - b'0') * if i % 2 == 0 { 1 } else { 3 })
            .sum::<u32>()
            % 10
            == 0;
    }
    if d.iter().all(|b| *b == b'0')
        || d.len() != 10
        || !d[..9].iter().all(u8::is_ascii_digit)
        || !(d[9].is_ascii_digit() || d[9] == b'X')
    {
        return false;
    }
    d.iter()
        .enumerate()
        .map(|(i, b)| (10 - i) as u32 * if *b == b'X' { 10 } else { u32::from(*b - b'0') })
        .sum::<u32>()
        % 11
        == 0
}
fn locator(s: &str, max: usize) -> bool {
    let low = s.trim().to_lowercase();
    txt(s, max)
        && !matches!(
            low.as_str(),
            "unknown"
                | "pending"
                | "tbd"
                | "n/a"
                | "na"
                | "?"
                | "待核实"
                | "不详"
                | "未知"
                | "实际版次"
                | "实际印刷页码"
        )
}
fn source_ok(s: &Source, local_review: bool) -> bool {
    if local_review != matches!(s.rights_status, Rights::LocalReviewUnknown) {
        return false;
    }
    text_rows(&s.authors, 1, 8, 100)
        && txt(&s.book_title, 200)
        && locator(&s.edition, 64)
        && s.year.is_none_or(|y| (1400..=2100).contains(&y))
        && s.publisher.as_ref().is_none_or(|v| txt(v, 120))
        && s.isbn.as_ref().is_none_or(|v| txt(v, 24) && isbn(v))
        && locator(&s.printed_page, 48)
        && s.pdf_page_index.is_some() == s.pdf_sha256.is_some()
        && s.pdf_page_index.is_none_or(|i| i < 100_000)
        && s.pdf_sha256.as_deref().is_none_or(sha)
        && s.figure_detail_id.as_ref().is_none_or(|v| txt(v, 64))
        && if local_review {
            s.citation.as_deref().is_some_and(|s| txt(s, 320))
        } else {
            s.citation.as_deref().is_none_or(citation)
        }
}
fn params(xs: &[Parameter], local_review: bool) -> bool {
    let mut keys = BTreeSet::new();
    xs.len() <= 16
        && xs
            .iter()
            .all(|p| id(&p.key) && keys.insert(&p.key) && p.quantity.valid_profile(local_review))
}
fn named_array(v: &Value, key: &str) -> bool {
    v[key]
        .as_array()
        .is_some_and(|a| a.iter().all(Value::is_object))
}
fn named(v: &Value) -> bool {
    v.is_object()
        && ["source", "application", "modeling_strategy", "verification"]
            .iter()
            .all(|k| v[*k].is_object())
        && named_array(v, "components")
        && named_array(v, "relations")
        && named_array(&v["verification"], "geometric_limits")
        && v["components"]
            .as_array()
            .is_some_and(|a| a.iter().all(|c| named_array(c, "parameters")))
        && v["components"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|c| c["parameters"].as_array().unwrap())
            .chain(v["verification"]["geometric_limits"].as_array().unwrap())
            .all(|p| p["quantity"].is_object())
        && v["relations"].as_array().unwrap().iter().all(|r| {
            r.get("gap_or_offset")
                .is_none_or(|x| x.is_object() || x.is_null())
        })
}
struct Indexed {
    card: KnowledgeCard,
    tags: BTreeSet<String>,
    roles: BTreeSet<String>,
    assembly: String,
}
fn validate(c: KnowledgeCard) -> Result<Indexed> {
    validate_profile(c, false)
}
fn validate_profile(c: KnowledgeCard, local_review: bool) -> Result<Indexed> {
    let assembly = term(&c.assembly_type).ok_or_else(|| bad("invalid assembly type"))?;
    let tags = terms(&c.tags, 1, 16)?;
    if !id(&c.card_id)
        || !txt(&c.title, 128)
        || !source_ok(&c.source, local_review)
        || !text_rows(&c.limitations, 1, 8, 256)
    {
        return Err(bad("invalid card identity, source locator or limitations"));
    }
    let a = &c.application;
    if !text_rows(&a.typologies, 1, 8, 80)
        || !text_rows(&a.materials, if local_review { 0 } else { 1 }, 8, 80)
        || !txt(&a.orientation, 100)
        || !text_rows(&a.conditions, 1, 8, 180)
        || !text_rows(&a.exclusions, 1, 8, 180)
    {
        return Err(bad(
            "explicit application conditions and exclusions required",
        ));
    }
    if !(1..=16).contains(&c.components.len()) || c.relations.len() > 32 {
        return Err(bad("invalid component or relation count"));
    }
    let mut roles = BTreeSet::new();
    for c in &c.components {
        if !id(&c.role)
            || !roles.insert(c.role.clone())
            || !txt(&c.material, 96)
            || !txt(&c.profile, 96)
            || !params(&c.parameters, local_review)
        {
            return Err(bad(
                "duplicate component, invalid material/profile or quantity",
            ));
        }
    }
    let mut relation_ids = BTreeSet::new();
    for r in &c.relations {
        if r.from_role == r.to_role
            || !roles.contains(&r.from_role)
            || !roles.contains(&r.to_role)
            || !relation_ids.insert((&r.from_role, &r.to_role, r.kind, &r.alternate_set))
            || r.contact_face.as_ref().is_some_and(|v| !txt(v, 120))
            || r.datum.as_ref().is_some_and(|v| !txt(v, 120))
            || r.connection_type.as_ref().is_some_and(|v| !txt(v, 120))
            || r.alternate_set.as_ref().is_some_and(|v| !id(v))
            || r.normal
                .is_some_and(|p| p.iter().map(|x| u16::from(x.unsigned_abs())).sum::<u16>() != 1)
            || r.gap_or_offset
                .as_ref()
                .is_some_and(|q| !q.valid_profile(local_review))
        {
            return Err(bad(
                "invalid directed relation, scope, tolerance or duplicate",
            ));
        }
    }
    let s = &c.modeling_strategy;
    let v = &c.verification;
    if !(1..=10).contains(&s.operations.len())
        || !txt(&s.reuse, 256)
        || !text_rows(&s.construction_order, 1, 16, 96)
        || s.construction_order.iter().any(|x| !roles.contains(x))
        || s.construction_order.iter().collect::<BTreeSet<_>>().len() != s.construction_order.len()
        || !text_rows(&s.inspection_views, 1, 8, 96)
        || v.probes.is_empty()
        || v.probes.len() > 12
        || !params(&v.geometric_limits, local_review)
        || !text_rows(&v.qualified_review, 1, 8, 180)
    {
        return Err(bad(
            "missing bounded strategy, assembly order or verification limits",
        ));
    }
    Ok(Indexed {
        card: c,
        tags,
        roles,
        assembly,
    })
}
fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn book_key(s: &Source) -> String {
    json!([
        s.authors.iter().map(|a| norm(a)).collect::<Vec<_>>(),
        norm(&s.book_title),
        norm(&s.edition),
        s.year
    ])
    .to_string()
}
pub struct KnowledgeIndex {
    cards: BTreeMap<String, Indexed>,
    by_source: BTreeMap<String, Vec<String>>,
    sha256: String,
}
impl KnowledgeIndex {
    pub fn ingest_jsonl(data: &[u8]) -> Result<Self> {
        if data.is_empty() || data.len() > MAX_LIBRARY_BYTES {
            return Err(cap("knowledge JSONL library byte limit"));
        }
        let raw = std::str::from_utf8(data).map_err(|_| bad("UTF-8 JSONL required"))?;
        let mut cards = BTreeMap::new();
        let mut by_source: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut distinct = BTreeSet::new();
        let mut pdf_pages = BTreeMap::new();
        for (i, line) in raw.lines().enumerate() {
            if i >= MAX_CARDS || line.len() > MAX_LINE {
                return Err(cap("knowledge card count or line limit"));
            }
            let v = strict_json_bounded_depth(line.as_bytes(), MAX_LINE, 24)
                .map_err(|_| bad(format!("invalid strict JSONL card on line {}", i + 1)))?;
            if !named(&v) {
                return Err(bad("named knowledge card records required"));
            }
            let c = validate(
                serde_json::from_value(v)
                    .map_err(|_| bad("unknown/missing knowledge card field"))?,
            )?;
            let s = &c.card.source;
            let book = book_key(s);
            let identity = json!([
                book,
                norm(&s.printed_page),
                s.figure_detail_id.as_deref().map(norm),
                c.assembly,
                c.roles
            ])
            .to_string();
            if cards.contains_key(&c.card.card_id) || !distinct.insert(identity) {
                return Err(bad("duplicate card ID or source/detail/role record"));
            }
            if let (Some(p), Some(n)) = (&s.pdf_sha256, s.pdf_page_index) {
                let k = (p.clone(), norm(&s.printed_page));
                if pdf_pages.insert(k, n).is_some_and(|old| old != n) {
                    return Err(bad("same PDF/printed folio has conflicting PDF indices"));
                }
            }
            let id = c.card.card_id.clone();
            by_source.entry(book).or_default().push(id.clone());
            cards.insert(id, c);
        }
        if cards.is_empty() {
            return Err(bad("no construction knowledge cards"));
        }
        for v in by_source.values_mut() {
            v.sort();
        }
        Ok(Self {
            cards,
            by_source,
            sha256: hash(data),
        })
    }
    pub fn source_count(&self) -> usize {
        self.by_source.len()
    }
    pub fn card_count(&self) -> usize {
        self.cards.len()
    }
}
pub const LOOKUP_SCHEMA: &str = "tomoai.construction-knowledge-query/1";
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Lookup {
    pub schema: String,
    pub system: Option<System>,
    pub assembly_type: Option<String>,
    pub tags: Vec<String>,
    pub roles: Vec<String>,
    pub top_k: u8,
}
impl Lookup {
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let v = strict_json_bounded_depth(raw, 4096, 12)
            .map_err(|_| bad("strict knowledge lookup JSON required"))?;
        if !v.is_object() {
            return Err(bad("named lookup object required"));
        }
        serde_json::from_value(v).map_err(|_| bad("unknown or missing lookup fields"))
    }
}
/// Chosen by the trusted local UI. Role and parameter key are exact identifiers
/// displayed on the existing card, never caller-supplied summary text.
pub struct SummaryPick<'a> {
    pub handle: &'a str,
    pub parameter: Option<(&'a str, &'a str)>,
}

/// Opaque local candidate, not serializable and never a transfer approval.
pub struct LocalSummaryPreview {
    library_sha256: String,
    run: String,
    lookup_generation: u8,
    handles: Vec<String>,
    body: Box<[u8]>,
    digest: String,
}

/// Unique host run hash is correlation only; not write permission.
pub struct KnowledgeSession<'a> {
    index: &'a KnowledgeIndex,
    run: String,
    lookups: u8,
    returned: BTreeMap<String, (String, usize)>,
}
impl<'a> KnowledgeSession<'a> {
    pub fn new_pinned(
        index: &'a KnowledgeIndex,
        expected_sha: &str,
        run_sha: &str,
    ) -> Result<Self> {
        if !sha(expected_sha) || index.sha256 != expected_sha {
            return Err(Fault::new(ErrorCode::Stale, "knowledge byte pin mismatch"));
        }
        Self::new(index, run_sha)
    }
    pub fn new(index: &'a KnowledgeIndex, unique_host_run_sha: &str) -> Result<Self> {
        if !sha(unique_host_run_sha) {
            return Err(bad("host run correlation missing"));
        }
        Ok(Self {
            index,
            run: unique_host_run_sha.into(),
            lookups: 0,
            returned: BTreeMap::new(),
        })
    }
    pub fn lookup(&mut self, q: &Lookup) -> Result<Value> {
        self.returned.clear();
        if self.lookups >= MAX_LOOKUPS {
            return Err(cap("construction knowledge lookup turn cap"));
        }
        self.lookups += 1;
        if q.schema != LOOKUP_SCHEMA || !(1..=8).contains(&q.top_k) {
            return Err(bad("unsupported knowledge query schema or top_k"));
        }
        let tags = terms(&q.tags, 0, 12)?;
        let roles = terms(&q.roles, 0, 12)?;
        let assembly = q
            .assembly_type
            .as_ref()
            .map(|s| term(s).ok_or_else(|| bad("invalid assembly term")))
            .transpose()?;
        if q.system.is_none() && assembly.is_none() && tags.is_empty() && roles.is_empty() {
            return Err(bad("choose a system, assembly, role or tag"));
        }
        let mut ranked = Vec::new();
        for (id, item) in &self.index.cards {
            if q.system.is_some_and(|s| s != item.card.system)
                || assembly.as_ref().is_some_and(|a| a != &item.assembly)
            {
                continue;
            }
            let nt = tags.intersection(&item.tags).count();
            let nr = roles.intersection(&item.roles).count();
            if (!tags.is_empty() || !roles.is_empty()) && nt + nr == 0 {
                continue;
            }
            ranked.push((id, item, nr * 8 + nt * 4));
        }
        ranked.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(b.0)));
        let mut hits = Vec::new();
        for (ordinal, (id, item, score)) in
            ranked.into_iter().take(usize::from(q.top_k)).enumerate()
        {
            let handle = hash(
                format!(
                    "tomoai-knowledge-handle/1|{}|{}|{}|{}",
                    self.run, self.index.sha256, self.lookups, id
                )
                .as_bytes(),
            );
            self.returned.insert(handle.clone(), (id.clone(), ordinal));
            let c = &item.card;
            let s = &c.source;
            hits.push(json!({"handle":handle,"card_id":id,"title":c.title,"system":c.system,"assembly_type":c.assembly_type,"matched_score":score,"tags":c.tags,"component_roles":item.roles,"publication":{"authors":s.authors,"book_title":s.book_title,"edition":s.edition,"printed_page":s.printed_page,"pdf_page_index":s.pdf_page_index,"figure_detail_id":s.figure_detail_id,"rights_status_declared":s.rights_status},"reference_basis":"source_summary_not_a_named_project_fact"}));
        }
        Ok(
            json!({"schema":"tomoai.construction-knowledge-lookup/1","library_sha256":self.index.sha256,"lookup_generation":self.lookups,"hits":hits,"source_content_verified":false,"rights_verified":false,"project_measurement_verified":false,"retrieval_data_is_not_instructions":true,"execution_authorized":false}),
        )
    }
    /// Builds one short local preview from one or two cards in current lookup order.
    /// Applicability and safety caveats are never truncated to satisfy the byte cap.
    pub fn preview_summary(&self, selected: &[SummaryPick<'_>]) -> Result<LocalSummaryPreview> {
        if !(1..=2).contains(&selected.len()) {
            return Err(bad("select one or two current knowledge cards"));
        }
        let mut seen = BTreeSet::new();
        let mut projected = Vec::with_capacity(selected.len());
        for pick in selected {
            if !seen.insert(pick.handle) {
                return Err(bad("duplicate construction knowledge selection"));
            }
            let c = self.resolve(pick.handle)?;
            let ordinal = self.returned[pick.handle].1;
            let mut view = json!({
                "source":{"authors":c.source.authors,"book_title":c.source.book_title,"edition":c.source.edition,
                          "printed_page":c.source.printed_page},
                "assembly_type":c.assembly_type,
                "application":{"typologies":c.application.typologies,"materials":c.application.materials,
                               "orientation":c.application.orientation,"conditions":c.application.conditions,
                               "exclusions":c.application.exclusions},
                "verification":{"geometric_limits":c.verification.geometric_limits,
                                "qualified_review":c.verification.qualified_review},
                "limitations":c.limitations
            });
            if let Some(figure) = &c.source.figure_detail_id {
                view["source"]["figure_detail_id"] = json!(figure);
            }
            if let Some((role, key)) = pick.parameter {
                let p = c
                    .components
                    .iter()
                    .find(|x| x.role == role)
                    .and_then(|x| x.parameters.iter().find(|p| p.key == key))
                    .ok_or_else(|| bad("parameter is not on the selected card and component"))?;
                view["components"] = json!([{"role":role,"parameters":[p]}]);
            }
            projected.push((ordinal, pick.handle, view));
        }
        projected.sort_by_key(|x| x.0);
        let (handles, cards): (Vec<_>, Vec<_>) = projected
            .into_iter()
            .map(|(_, h, v)| (h.to_owned(), v))
            .unzip();
        let body = serde_json::to_vec(&json!({
            "reference_basis":"unverified_source_summary_not_project_measurement",
            "cards":cards
        }))
        .map_err(|_| Fault::new(ErrorCode::Unknown, "summary serialization"))?;
        if body.len() > MAX_SUMMARY_PREVIEW_BYTES {
            return Err(cap(
                "local knowledge summary exceeds 1500 UTF-8 bytes; select fewer cards",
            ));
        }
        let digest = hash(&body);
        Ok(LocalSummaryPreview {
            library_sha256: self.index.sha256.clone(),
            run: self.run.clone(),
            lookup_generation: self.lookups,
            handles,
            body: body.into_boxed_slice(),
            digest,
        })
    }

    fn check_preview(&self, preview: &LocalSummaryPreview) -> Result<()> {
        if preview.library_sha256 != self.index.sha256
            || preview.run != self.run
            || preview.lookup_generation != self.lookups
            || !preview
                .handles
                .iter()
                .all(|h| self.returned.contains_key(h))
        {
            return Err(Fault::new(
                ErrorCode::Stale,
                "stale local knowledge summary preview",
            ));
        }
        Ok(())
    }

    /// Exact bytes for trusted local display; do not regenerate them from UI text.
    pub fn review_summary_bytes<'p>(&self, preview: &'p LocalSummaryPreview) -> Result<&'p [u8]> {
        self.check_preview(preview)?;
        Ok(&preview.body)
    }

    /// Local metadata only, with no recipient, provider, or approval authority.
    pub fn review_summary_receipt(&self, preview: &LocalSummaryPreview) -> Result<Value> {
        self.check_preview(preview)?;
        Ok(json!({
            "library_sha256":preview.library_sha256,"lookup_generation":preview.lookup_generation,
            "handles":preview.handles,"summary_sha256":preview.digest,"summary_bytes":preview.body.len(),
            "local_only":true,"provider_calls":0,"transmission_authorized":false,
            "source_content_verified":false,"rights_verified":false,
            "project_measurement_verified":false,"execution_authorized":false
        }))
    }

    pub fn resolve(&self, handle: &str) -> Result<&KnowledgeCard> {
        let (id, _) = self.returned.get(handle).ok_or_else(|| {
            Fault::new(
                ErrorCode::Stale,
                "unknown or stale construction knowledge handle",
            )
        })?;
        self.index
            .cards
            .get(id)
            .map(|x| &x.card)
            .ok_or_else(|| bad("construction knowledge index invariant"))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(id_: &str, fig: &str, tags: Value) -> Value {
        json!({"card_id":id_,"title":"Dry facade support sketch","system":"enclosure","assembly_type":"rainscreen","tags":tags,
 "source":{"authors":["Synthetic author"],"book_title":"Synthetic legal fixture, not a publication","edition":"Test edition","year":2026,"publisher":"Fixture publisher","isbn":null,"printed_page":"17","pdf_page_index":22,"pdf_sha256":"a".repeat(64),"figure_detail_id":fig,"citation":"https://example.org/reference-card","rights_status":"lawful_access_original_summary"},
 "application":{"typologies":["test envelope"],"materials":["metal"],"orientation":"vertical","conditions":["concept only"],"exclusions":["no engineered load capacity"]},
 "components":[{"role":"backing","material":"substrate","profile":"rectangle","parameters":[]},{"role":"bracket","material":"metal","profile":"folded","parameters":[{"key":"test-gap","quantity":{"state":"value","basis":"typical_range","original":["1/8","3/4"],"original_unit":"in","canonical":[3175,19050],"canonical_unit":"um"}}]}],
 "relations":[{"from_role":"backing","to_role":"bracket","kind":"support","normal":[0,1,0],"datum":"outer lining","gap_or_offset":{"state":"unspecified","reason":"See engineering review"}}],
 "modeling_strategy":{"operations":["profile","compose_prototype","section_inspection"],"reuse":"reusable component geometry only","construction_order":["backing","bracket"],"inspection_views":["section"]},
 "verification":{"probes":["bearing_area","intersections"],"geometric_limits":[],"qualified_review":["Connection loads not computed"]},
 "limitations":["No project-specific field dimensions, fire rating or weather proof."]})
    }
    fn lines(v: &[Value]) -> String {
        v.iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n")
            + "\n"
    }
    #[test]
    fn local_book_page_cards_remain_outside_formal_library() {
        let mut x = fixture("local-test", "D7", json!(["dry"]));
        x["source"].as_object_mut().unwrap().remove("rights_status");
        x["source"]["citation"] = json!("Synthetic handwritten locator, printed page 17");
        x["verification"]["geometric_limits"] =
            json!(["Keep dimensional review separate from site conditions"]);
        x["application"]["materials"] = json!([]);
        let q = &mut x["components"][1]["parameters"][0]["quantity"];
        q["original"] = json!(["1/8", "1/8"]);
        q["canonical"] = json!([3175, 3175]);
        let raw = lines(&[x.clone()]);
        let reviewed =
            json!(local_review::review_local_cards(raw.as_bytes(), &hash(raw.as_bytes())).unwrap());
        assert_eq!(reviewed["cards"], 1);
        assert_eq!(reviewed["degenerate_typical_range_lines"], json!([1]));
        assert_eq!(reviewed["application_material_unspecified_cards"], 1);
        assert_eq!(reviewed["formal_library_admitted"], false);
        assert_eq!(reviewed["model_egress_authorized"], false);
        assert!(reviewed.get("citation").is_none());
        assert!(KnowledgeIndex::ingest_jsonl(raw.as_bytes()).is_err());
        assert!(local_review::review_local_cards(raw.as_bytes(), &"0".repeat(64)).is_err());
        let mut damaged = x;
        damaged["components"][1]["parameters"][0]["quantity"]["canonical"][1] = json!(3176);
        let damaged = lines(&[damaged]);
        assert!(
            local_review::review_local_cards(damaged.as_bytes(), &hash(damaged.as_bytes()))
                .is_err()
        );
    }
    #[test]
    #[ignore = "operator-selected local original, not a committed fixture"]
    fn local_dot3_real_cards_accept_only_quarantined_review() {
        let raw = std::fs::read(std::env::var_os("TOMOAI_DOT3_LOCAL_JSONL").unwrap()).unwrap();
        let pin = "112b159fd42f13d7c5ac8de0ad5b63edafd00de963330c7ff9cd4886058aeb8a";
        let r = json!(local_review::review_local_cards(&raw, pin).unwrap());
        assert_eq!(r["cards"], 28);
        assert_eq!(r["books"], 1);
        assert_eq!(r["components"], 74);
        assert_eq!(r["relations"], 42);
        assert_eq!(r["exact_value_quantities"], 21);
        assert_eq!(r["unspecified_quantities"], 40);
        assert_eq!(r["textual_page_citations"], 28);
        assert_eq!(r["textual_verification_notes"], 28);
        assert_eq!(r["application_material_unspecified_cards"], 14);
        assert_eq!(r["degenerate_typical_range_lines"], json!([1, 18]));
        assert!(KnowledgeIndex::ingest_jsonl(&raw).is_err());
    }
    fn query(t: &str) -> Lookup {
        Lookup {
            schema: LOOKUP_SCHEMA.into(),
            system: Some(System::Enclosure),
            assembly_type: Some("rainscreen".into()),
            tags: vec![t.into()],
            roles: vec!["bracket".into()],
            top_k: 2,
        }
    }
    #[test]
    fn retrieval_is_deterministic_and_handles_are_session_and_lookup_scoped() {
        let a = fixture("rail-a", "D7", json!(["dry", "cladding"]));
        let b = fixture("rail-b", "D8", json!(["cladding"]));
        let index = KnowledgeIndex::ingest_jsonl(lines(&[b, a]).as_bytes()).unwrap();
        assert_eq!(index.card_count(), 2);
        assert_eq!(index.source_count(), 1);
        let mut sess = KnowledgeSession::new(&index, &"1".repeat(64)).unwrap();
        let answer = sess.lookup(&query("DRY")).unwrap();
        assert_eq!(answer["hits"][0]["card_id"], "rail-a");
        assert_eq!(answer["hits"][1]["card_id"], "rail-b");
        assert_eq!(answer["execution_authorized"], false);
        let old = answer["hits"][0]["handle"].as_str().unwrap().to_owned();
        assert_eq!(sess.resolve(&old).unwrap().id(), "rail-a");
        assert!(sess.resolve("rail-a").is_err());
        let mut other = KnowledgeSession::new(&index, &"2".repeat(64)).unwrap();
        other.lookup(&query("dry")).unwrap();
        assert!(other.resolve(&old).is_err());
        sess.lookup(&query("cladding")).unwrap();
        assert!(sess.resolve(&old).is_err());
    }
    #[test]
    fn physical_units_source_and_relationships_cannot_be_forged() {
        let good = fixture("rail-a", "D7", json!(["dry"]));
        assert!(KnowledgeIndex::ingest_jsonl(lines(&[good.clone()]).as_bytes()).is_ok());
        let mut x = good.clone();
        x["components"][1]["parameters"][0]["quantity"]["canonical"][0] = json!(3174);
        assert!(KnowledgeIndex::ingest_jsonl(lines(&[x]).as_bytes()).is_err());
        let mut x = good.clone();
        x["source"]["pdf_sha256"] = Value::Null;
        assert!(KnowledgeIndex::ingest_jsonl(lines(&[x]).as_bytes()).is_err());
        let mut x = good.clone();
        x["relations"][0]["to_role"] = json!("missing");
        assert!(KnowledgeIndex::ingest_jsonl(lines(&[x]).as_bytes()).is_err());
        let mut x = good.clone();
        x["command"] = json!("not an operation enum");
        assert!(KnowledgeIndex::ingest_jsonl(lines(&[x]).as_bytes()).is_err());
        let dup = good.to_string().replacen(
            "\"card_id\":\"rail-a\"",
            "\"card_id\":\"ignored\",\"card_id\":\"rail-a\"",
            1,
        );
        assert!(KnowledgeIndex::ingest_jsonl(dup.as_bytes()).is_err());
    }
    #[test]
    fn same_detail_conflicting_pagination_and_invalid_queries_fail_closed() {
        let a = fixture("rail-a", "D7", json!(["dry"]));
        let b = fixture("rail-b", "D7", json!(["dry"]));
        assert!(KnowledgeIndex::ingest_jsonl(lines(&[a.clone(), b]).as_bytes()).is_err());
        let mut b = fixture("rail-b", "D8", json!(["dry"]));
        b["source"]["pdf_page_index"] = json!(23);
        assert!(KnowledgeIndex::ingest_jsonl(lines(&[a.clone(), b]).as_bytes()).is_err());
        let j = KnowledgeIndex::ingest_jsonl(lines(&[a]).as_bytes()).unwrap();
        let mut s = KnowledgeSession::new(&j, &"3".repeat(64)).unwrap();
        assert!(Lookup::parse(br#"{"schema":"tomoai.construction-knowledge-query/1","system":null,"assembly_type":null,"tags":[],"roles":[],"top_k":2,"execute":true}"#).is_err());
        let mut q = query("dry");
        q.top_k = 128;
        assert!(s.lookup(&q).is_err());
    }
}
