//! Bounded public Wikimedia identity leads. Only numeric page IDs previously
//! observed by the host's search may be passed by the host. No URL comes from
//! the caller or from returned JSON, and no lead authenticates a building.
use crate::{
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};

pub const MAX_IDENTITY_CANDIDATES: usize = 5;
pub const MAX_IDENTITY_LANGUAGES: usize = 3;
pub const MAX_IDENTITY_RESPONSE_BYTES: usize = 256 * 1024;
pub const MAX_IDENTITY_CALLS: usize = MAX_IDENTITY_LANGUAGES + MAX_IDENTITY_CANDIDATES + 1;
const TIMEOUT: Duration = Duration::from_secs(45);
const MAX_PAGE_ID: u64 = 9_007_199_254_740_991;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WikiLanguage {
    Zh,
    En,
    Fr,
    Nl,
    De,
    Es,
}
impl WikiLanguage {
    fn endpoint(self) -> &'static str {
        match self {
            Self::Zh => "https://zh.wikipedia.org/w/api.php",
            Self::En => "https://en.wikipedia.org/w/api.php",
            Self::Fr => "https://fr.wikipedia.org/w/api.php",
            Self::Nl => "https://nl.wikipedia.org/w/api.php",
            Self::De => "https://de.wikipedia.org/w/api.php",
            Self::Es => "https://es.wikipedia.org/w/api.php",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageCandidate {
    pub language: WikiLanguage,
    pub page_id: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Query {
    Pages(WikiLanguage, Vec<u64>),
    Classes(String),
    Entities(Vec<String>),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityRequest(Query);
impl IdentityRequest {
    pub fn endpoint(&self) -> &'static str {
        match &self.0 {
            Query::Pages(language, _) => language.endpoint(),
            Query::Classes(_) | Query::Entities(_) => "https://www.wikidata.org/w/api.php",
        }
    }

    /// URL-encode each value as one query parameter, without redirect or retry.
    pub fn params(&self) -> Vec<(&'static str, String)> {
        match &self.0 {
            Query::Pages(_, ids) => vec![
                ("action", "query".into()),
                (
                    "pageids",
                    ids.iter().map(u64::to_string).collect::<Vec<_>>().join("|"),
                ),
                ("prop", "pageprops|langlinks".into()),
                ("lllimit", "100".into()),
                ("ppprop", "wikibase_item|disambiguation".into()),
                ("format", "json".into()),
                ("formatversion", "2".into()),
            ],
            Query::Classes(id) => vec![
                ("action", "wbgetclaims".into()),
                ("entity", id.clone()),
                ("property", "P31".into()),
                ("format", "json".into()),
            ],
            Query::Entities(ids) => vec![
                ("action", "wbgetentities".into()),
                ("ids", ids.join("|")),
                ("props", "info|sitelinks|claims".into()),
                (
                    "sitefilter",
                    "zhwiki|enwiki|frwiki|nlwiki|dewiki|eswiki|commonswiki".into(),
                ),
                ("format", "json".into()),
            ],
        }
    }

    fn phase(&self) -> IdentityPhase {
        match self.0 {
            Query::Pages(..) => IdentityPhase::PageProperties,
            Query::Classes(_) => IdentityPhase::WikidataClasses,
            Query::Entities(_) => IdentityPhase::WikidataEntities,
        }
    }
}

pub struct IdentityResponse {
    pub http_status: u16,
    pub body: Vec<u8>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentityTransportFailure {
    Timeout,
    TooLarge,
    Unavailable,
}
pub trait IdentityTransport {
    /// Host-bound HTTPS GET. No redirects or retries, enforce both the shared
    /// deadline and MAX_IDENTITY_RESPONSE_BYTES while reading (also checked
    /// at the parser boundary). Never pass model-provided headers or targets.
    fn get(
        &mut self,
        request: &IdentityRequest,
        deadline: Instant,
    ) -> std::result::Result<IdentityResponse, IdentityTransportFailure>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IdentityPhase {
    PageProperties,
    WikidataClasses,
    WikidataEntities,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IdentityCallStatus {
    Decoded,
    InvalidResponse,
    HttpRejected,
    RateLimited,
    ServiceUnavailable,
    Timeout,
    TooLarge,
    Unavailable,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IdentityCall {
    pub phase: IdentityPhase,
    pub endpoint: &'static str,
    pub status: IdentityCallStatus,
    pub http_status: Option<u16>,
    pub response_bytes: Option<usize>,
    pub response_sha256: Option<String>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IdentityKind {
    Building,
    Place,
    Disambiguation,
    Unknown,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IdentityReason {
    WikidataBuildingClass,
    WikidataPlaceClass,
    WikipediaDisambiguation,
    WikidataDisambiguation,
    ConflictingClasses,
    UnrecognizedClass,
    BuildingDetailsUnavailable,
    MissingPage,
    MissingEntity,
    NoWikidataItem,
    BindingMismatch,
    Unavailable,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IdentitySite {
    ZhWiki,
    EnWiki,
    FrWiki,
    NlWiki,
    DeWiki,
    EsWiki,
    Commons,
}
impl From<WikiLanguage> for IdentitySite {
    fn from(language: WikiLanguage) -> Self {
        match language {
            WikiLanguage::Zh => Self::ZhWiki,
            WikiLanguage::En => Self::EnWiki,
            WikiLanguage::Fr => Self::FrWiki,
            WikiLanguage::Nl => Self::NlWiki,
            WikiLanguage::De => Self::DeWiki,
            WikiLanguage::Es => Self::EsWiki,
        }
    }
}
const SITES: [(IdentitySite, &str); 7] = [
    (IdentitySite::ZhWiki, "zhwiki"),
    (IdentitySite::EnWiki, "enwiki"),
    (IdentitySite::FrWiki, "frwiki"),
    (IdentitySite::NlWiki, "nlwiki"),
    (IdentitySite::DeWiki, "dewiki"),
    (IdentitySite::EsWiki, "eswiki"),
    (IdentitySite::Commons, "commonswiki"),
];
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IdentitySitelink {
    pub site: IdentitySite,
    pub title: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RegistryKind {
    UnescoWorldHeritage,
    DutchNationalMonument,
    NationalHeritageListEngland,
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct RegistryClaim {
    pub registry: RegistryKind,
    pub identifier: String,
}
/// Page-provided interlanguage link, never an independently verified subject.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PageLanguageAlias {
    pub language: WikiLanguage,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IdentityCandidate {
    pub page: PageCandidate,
    pub title: Option<String>,
    pub qid: Option<String>,
    pub kind: IdentityKind,
    pub reason: IdentityReason,
    pub sitelinks: Vec<IdentitySitelink>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub page_language_aliases: Vec<PageLanguageAlias>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_aliases_more_not_requested: Option<bool>,
    pub registry_claims: Vec<RegistryClaim>,
    pub registry_conflicts: Vec<RegistryKind>,
    pub wikidata_lastrevid: Option<u64>,
    pub identity_verified: bool,
}
impl IdentityCandidate {
    fn unknown(page: PageCandidate) -> Self {
        Self {
            page,
            title: None,
            qid: None,
            kind: IdentityKind::Unknown,
            reason: IdentityReason::Unavailable,
            sitelinks: vec![],
            page_language_aliases: vec![],
            page_aliases_more_not_requested: None,
            registry_claims: vec![],
            registry_conflicts: vec![],
            wikidata_lastrevid: None,
            identity_verified: false,
        }
    }
}
#[derive(Debug, Clone, Serialize)]
pub struct IdentityReport {
    pub schema: &'static str,
    pub candidates: Vec<IdentityCandidate>,
    pub calls: Vec<IdentityCall>,
    pub transport_attempts: usize,
    /// The resolver never chooses a winner, even if only one building is returned.
    pub selected_qid: Option<String>,
    pub identity_verified: bool,
    pub execution_authorized: bool,
}
fn bad() -> Fault {
    Fault::new(
        ErrorCode::InvalidIntent,
        "one to five distinct live Wikimedia page IDs in up to three supported languages required",
    )
}
fn qid(s: &str) -> bool {
    s.strip_prefix('Q').is_some_and(|n| {
        (1..=12).contains(&n.len()) && !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit())
    })
}
fn public_title(s: &str) -> Option<String> {
    // Use as display text only, never as a path or a new target.
    (!s.trim().is_empty() && s.len() <= 255 && !s.chars().any(|c| {
        c.is_control() || matches!(c, '<'|'>'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
    })).then(|| s.to_owned())
}
fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn read_response<T>(
    transport: &mut impl IdentityTransport,
    request: IdentityRequest,
    deadline: Instant,
    calls: &mut Vec<IdentityCall>,
    parse: impl FnOnce(&Value) -> Option<T>,
) -> Option<T> {
    if Instant::now() >= deadline || calls.len() >= MAX_IDENTITY_CALLS {
        return None;
    }
    let mut call = IdentityCall {
        phase: request.phase(),
        endpoint: request.endpoint(),
        status: IdentityCallStatus::Unavailable,
        http_status: None,
        response_bytes: None,
        response_sha256: None,
    };
    let answer = match transport.get(&request, deadline) {
        Err(failure) => {
            call.status = match failure {
                IdentityTransportFailure::Timeout => IdentityCallStatus::Timeout,
                IdentityTransportFailure::TooLarge => IdentityCallStatus::TooLarge,
                IdentityTransportFailure::Unavailable => IdentityCallStatus::Unavailable,
            };
            None
        }
        Ok(res) => {
            call.http_status = Some(res.http_status);
            call.response_bytes = Some(res.body.len());
            if Instant::now() >= deadline {
                call.status = IdentityCallStatus::Timeout;
                None
            } else if res.http_status == 429 {
                call.status = IdentityCallStatus::RateLimited;
                None
            } else if res.http_status == 503 {
                call.status = IdentityCallStatus::ServiceUnavailable;
                None
            } else if res.body.len() > MAX_IDENTITY_RESPONSE_BYTES {
                call.status = IdentityCallStatus::TooLarge;
                None
            } else {
                call.response_sha256 = Some(digest(&res.body));
                if res.http_status != 200 {
                    call.status = IdentityCallStatus::HttpRejected;
                    None
                } else {
                    let value = strict_json_bounded(&res.body, MAX_IDENTITY_RESPONSE_BYTES).ok();
                    if value
                        .as_ref()
                        .and_then(|v| v.get("error"))
                        .and_then(|e| e["code"].as_str())
                        .is_some_and(|s| matches!(s, "ratelimited" | "maxlag"))
                    {
                        call.status = IdentityCallStatus::RateLimited;
                        None
                    } else {
                        let value = value.as_ref().and_then(parse);
                        call.status = if value.is_some() {
                            IdentityCallStatus::Decoded
                        } else {
                            IdentityCallStatus::InvalidResponse
                        };
                        value
                    }
                }
            }
        }
    };
    calls.push(call);
    answer
}

#[derive(Clone)]
struct PageRow {
    title: Option<String>,
    item: Option<String>,
    reason: IdentityReason,
    page_language_aliases: Vec<PageLanguageAlias>,
    page_aliases_more_not_requested: Option<bool>,
}
fn page_rows(v: &Value, ids: &[u64]) -> Option<BTreeMap<u64, PageRow>> {
    if v.get("error").is_some() {
        return None;
    }
    // The new optional langlinks property can paginate independently; base
    // page IDs/title/pageprops still have to be complete. Never request more.
    let more_aliases = if let Some(c) = v.get("continue") {
        let c = c.as_object()?;
        if !c.contains_key("llcontinue") || c.keys().any(|k| k != "llcontinue" && k != "continue") {
            return None;
        }
        true
    } else {
        false
    };
    let rows = v["query"]["pages"].as_array()?;
    if rows.len() != ids.len() {
        return None;
    }
    let mut out = BTreeMap::new();
    for page in rows {
        let id = page["pageid"].as_u64()?;
        if !ids.contains(&id) || out.contains_key(&id) {
            return None;
        }
        let row = if page["missing"] == true {
            PageRow {
                title: None,
                item: None,
                reason: IdentityReason::MissingPage,
                page_language_aliases: vec![],
                page_aliases_more_not_requested: None,
            }
        } else {
            if page["ns"].as_i64()? != 0 {
                return None;
            }
            let title = Some(public_title(page["title"].as_str()?)?);
            let props = match page.get("pageprops") {
                Some(value) => Some(value.as_object()?),
                None => None,
            };
            let disambiguation = props.is_some_and(|p| p.contains_key("disambiguation"));
            let item = match props.and_then(|p| p.get("wikibase_item")) {
                Some(value) => Some(value.as_str().filter(|s| qid(s))?.to_owned()),
                None => None,
            };
            // Malformed optional alias metadata cannot erase an otherwise
            // valid page identity candidate. Never merge conflicting titles.
            let mut aliases = BTreeMap::new();
            let mut conflicted = BTreeSet::new();
            let mut incomplete = more_aliases;
            if let Some(links) = page.get("langlinks") {
                if let Some(links) = links.as_array().filter(|xs| xs.len() <= 100) {
                    for x in links {
                        let Ok(lang) = serde_json::from_value::<WikiLanguage>(x["lang"].clone())
                        else {
                            continue;
                        };
                        let Some(t) = x["title"].as_str().and_then(public_title) else {
                            incomplete = true;
                            continue;
                        };
                        if aliases.get(&lang).is_some_and(|previous| previous != &t) {
                            conflicted.insert(lang);
                            incomplete = true;
                        }
                        aliases.insert(lang, t);
                    }
                } else {
                    incomplete = true;
                }
            }
            let page_language_aliases = aliases
                .into_iter()
                .filter(|(lang, _)| !conflicted.contains(lang))
                .map(|(language, title)| PageLanguageAlias { language, title })
                .collect();
            PageRow {
                title,
                item,
                page_language_aliases,
                page_aliases_more_not_requested: (page.get("langlinks").is_some() || more_aliases)
                    .then_some(incomplete),
                reason: if disambiguation {
                    IdentityReason::WikipediaDisambiguation
                } else if props.is_none_or(|p| !p.contains_key("wikibase_item")) {
                    IdentityReason::NoWikidataItem
                } else {
                    IdentityReason::Unavailable
                },
            }
        };
        out.insert(id, row);
    }
    Some(out)
}
fn values<'a>(claims: &'a Value, property: &str) -> Option<Vec<&'a Value>> {
    let Some(rows) = claims.get(property) else {
        return Some(vec![]);
    };
    let rows = rows.as_array()?;
    if rows.len() > 32 {
        return None;
    }
    let mut out = Vec::new();
    for row in rows {
        match row["rank"].as_str()? {
            "deprecated" => continue,
            "normal" | "preferred" => {}
            _ => return None,
        }
        let snak = &row["mainsnak"];
        if snak["property"].as_str()? != property {
            return None;
        }
        match snak["snaktype"].as_str()? {
            "somevalue" | "novalue" => {}
            "value" => out.push(snak["datavalue"].get("value")?),
            _ => return None,
        }
    }
    Some(out)
}
fn read_classes(claims: &Value) -> Option<BTreeSet<&str>> {
    let mut classes = BTreeSet::new();
    for val in values(claims, "P31")? {
        if val["entity-type"].as_str()? != "item" {
            return None;
        }
        let label = val["id"].as_str().filter(|s| qid(s))?;
        if label[1..].parse::<u64>().ok()? != val["numeric-id"].as_u64()? {
            return None;
        }
        classes.insert(label);
    }
    Some(classes)
}

fn class_row(v: &Value, id: &str) -> Option<(IdentityKind, IdentityReason)> {
    // Live wbgetclaims returns a claims map without a success field;
    // if present, require success rather than accepting an API error.
    if v.get("error").is_some()
        || v.get("continue").is_some()
        || v.get("success").is_some_and(|flag| flag != 1)
    {
        return None;
    }
    let claims = &v["claims"];
    if !object_or_empty_array(claims) {
        return None;
    }
    if let Some(props) = claims.as_object() {
        if props.keys().any(|key| key != "P31") {
            return None;
        }
    }
    if let Some(statements) = claims.get("P31") {
        for statement in statements.as_array()? {
            let (owner, guid) = statement["id"].as_str()?.split_once('$')?;
            if owner != id
                || !(1..=80).contains(&guid.len())
                || !guid.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
            {
                return None;
            }
        }
    }
    Some(classify(&read_classes(claims)?))
}

fn classify(classes: &BTreeSet<&str>) -> (IdentityKind, IdentityReason) {
    // Schema-level type IDs, not case or project IDs. Deliberately no class
    // inference from titles or heritage status; no recursive ontology walks.
    const BUILDING: &[&str] = &[
        "Q41176", "Q3947", "Q3950", "Q1307276", "Q2087181", "Q23413", "Q16970", "Q153562",
        "Q24354", "Q2977",
    ];
    const PLACE: &[&str] = &[
        "Q515", "Q6256", "Q486972", "Q56061", "Q82794", "Q1500350", "Q35657",
        "Q134390",  // province of the Netherlands
        "Q2039348", // municipality of the Netherlands
    ];
    let building = BUILDING.iter().any(|x| classes.contains(x));
    let place = PLACE.iter().any(|x| classes.contains(x));
    let disambiguation = classes.contains("Q4167410");
    match (building, place, disambiguation) {
        (true, false, false) => (
            IdentityKind::Building,
            IdentityReason::WikidataBuildingClass,
        ),
        (false, true, false) => (IdentityKind::Place, IdentityReason::WikidataPlaceClass),
        (false, false, true) => (
            IdentityKind::Disambiguation,
            IdentityReason::WikidataDisambiguation,
        ),
        (false, false, false) => (IdentityKind::Unknown, IdentityReason::UnrecognizedClass),
        _ => (IdentityKind::Unknown, IdentityReason::ConflictingClasses),
    }
}

#[derive(Clone)]
struct EntityRow {
    kind: IdentityKind,
    reason: IdentityReason,
    sitelinks: Vec<IdentitySitelink>,
    registry_claims: Vec<RegistryClaim>,
    registry_conflicts: Vec<RegistryKind>,
    lastrevid: Option<u64>,
}
// MediaWiki may serialize an empty associative PHP array as [] instead
// of {}; accept only that one alternate spelling, not arbitrary arrays.
fn object_or_empty_array(v: &Value) -> bool {
    v.is_object() || v.as_array().is_some_and(Vec::is_empty)
}
fn entity_rows(v: &Value, ids: &[String]) -> Option<BTreeMap<String, Option<EntityRow>>> {
    if v.get("error").is_some() || v.get("continue").is_some() {
        return None;
    }
    let rows = v["entities"].as_object()?;
    if v["success"] != 1 || rows.len() != ids.len() {
        return None;
    }
    let mut out = BTreeMap::new();
    for id in ids {
        let entity = rows.get(id)?.as_object()?;
        let get = |k: &str| entity.get(k);
        if get("id")?.as_str()? != id {
            return None;
        }
        if get("missing").is_some_and(|v| v == "" || v == true) {
            out.insert(id.clone(), None);
            continue;
        }
        if get("type")?.as_str()? != "item" {
            return None;
        }
        let lastrevid = Some(
            get("lastrevid")?
                .as_u64()
                .filter(|n| (1..=MAX_PAGE_ID).contains(n))?,
        );
        let claims = get("claims")?;
        if !object_or_empty_array(claims) {
            return None;
        }
        let (kind, reason) = classify(&read_classes(claims)?);
        let raw_links = get("sitelinks")?;
        if !object_or_empty_array(raw_links) {
            return None;
        }
        let mut sitelinks = Vec::new();
        for (site, key) in SITES {
            if let Some(link) = raw_links.get(key) {
                if link["site"].as_str()? != key {
                    return None;
                }
                let title = public_title(link["title"].as_str()?)?;
                if site != IdentitySite::Commons || title.starts_with("Category:") {
                    sitelinks.push(IdentitySitelink { site, title });
                }
            }
        }
        let mut registry_claims = Vec::new();
        let mut registry_conflicts = Vec::new();
        for (property, registry) in [
            ("P757", RegistryKind::UnescoWorldHeritage),
            ("P359", RegistryKind::DutchNationalMonument),
            ("P1216", RegistryKind::NationalHeritageListEngland),
        ] {
            let mut found = BTreeSet::new();
            for value in values(claims, property)? {
                let token = value.as_str()?;
                // Numeric property forms only. Serial subcomponents and unknown
                // identifiers cannot be silently promoted to a parent registry ID.
                if (1..=12).contains(&token.len())
                    && token.bytes().all(|b| b.is_ascii_digit())
                    && !token.starts_with('0')
                {
                    found.insert(token);
                }
            }
            if found.len() > 1 {
                registry_conflicts.push(registry);
            }
            for id in found {
                registry_claims.push(RegistryClaim {
                    registry,
                    identifier: id.to_owned(),
                });
            }
        }
        out.insert(
            id.clone(),
            Some(EntityRow {
                kind,
                reason,
                sitelinks,
                registry_claims,
                registry_conflicts,
                lastrevid,
            }),
        );
    }
    Some(out)
}

pub fn resolve_identity(
    pages: &[PageCandidate],
    transport: &mut impl IdentityTransport,
) -> Result<IdentityReport> {
    if pages.is_empty() || pages.len() > MAX_IDENTITY_CANDIDATES {
        return Err(bad());
    }
    let mut groups: BTreeMap<WikiLanguage, Vec<u64>> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for page in pages {
        if !(1..=MAX_PAGE_ID).contains(&page.page_id) || !seen.insert(*page) {
            return Err(bad());
        }
        groups.entry(page.language).or_default().push(page.page_id);
    }
    if groups.len() > MAX_IDENTITY_LANGUAGES {
        return Err(bad());
    }
    let deadline = Instant::now() + TIMEOUT;
    let mut calls = vec![];
    let mut candidates: Vec<_> = pages
        .iter()
        .copied()
        .map(IdentityCandidate::unknown)
        .collect();
    for (language, ids) in groups {
        let rows = read_response(
            transport,
            IdentityRequest(Query::Pages(language, ids.clone())),
            deadline,
            &mut calls,
            |v| page_rows(v, &ids),
        );
        if let Some(rows) = rows {
            for row in candidates
                .iter_mut()
                .filter(|r| r.page.language == language)
            {
                let observed = &rows[&row.page.page_id];
                row.title = observed.title.clone();
                row.qid = observed.item.clone();
                row.reason = observed.reason;
                row.page_language_aliases = observed.page_language_aliases.clone();
                row.page_aliases_more_not_requested = observed.page_aliases_more_not_requested;
                if row.reason == IdentityReason::WikipediaDisambiguation {
                    row.kind = IdentityKind::Disambiguation;
                }
            }
        }
        if calls.last().is_some_and(|c| {
            matches!(
                c.status,
                IdentityCallStatus::RateLimited
                    | IdentityCallStatus::ServiceUnavailable
                    | IdentityCallStatus::Timeout
            )
        }) {
            break;
        }
    }
    let ids: BTreeSet<_> = candidates
        .iter()
        .filter(|c| c.kind != IdentityKind::Disambiguation)
        .filter_map(|c| c.qid.clone())
        .collect();
    // Geographic/institution entities may have >256KiB unfiltered claims.
    // Ask only for P31 for each observed QID, then read full metadata for
    // building candidates only. Never retry the oversized broad entity query.
    let should_stop = |calls: &[IdentityCall]| {
        calls.last().is_some_and(|c| {
            matches!(
                c.status,
                IdentityCallStatus::RateLimited
                    | IdentityCallStatus::ServiceUnavailable
                    | IdentityCallStatus::Timeout
            )
        })
    };
    let mut building_ids = Vec::new();
    for id in ids {
        if should_stop(&calls) {
            break;
        }
        let classified = read_response(
            transport,
            IdentityRequest(Query::Classes(id.clone())),
            deadline,
            &mut calls,
            |v| class_row(v, &id),
        );
        let Some((kind, reason)) = classified else {
            continue;
        };
        if kind == IdentityKind::Building {
            building_ids.push(id.clone());
        }
        for row in candidates
            .iter_mut()
            .filter(|c| c.kind != IdentityKind::Disambiguation && c.qid.as_ref() == Some(&id))
        {
            if kind == IdentityKind::Building {
                row.reason = IdentityReason::BuildingDetailsUnavailable;
            } else {
                row.kind = kind;
                row.reason = reason;
            }
        }
    }
    if !building_ids.is_empty() && !should_stop(&calls) {
        let ids = building_ids;
        let rows = read_response(
            transport,
            IdentityRequest(Query::Entities(ids.clone())),
            deadline,
            &mut calls,
            |v| entity_rows(v, &ids),
        );
        if let Some(rows) = rows {
            for row in candidates
                .iter_mut()
                .filter(|c| c.reason == IdentityReason::BuildingDetailsUnavailable)
            {
                let Some(qid) = &row.qid else {
                    continue;
                };
                let Some(entity) = rows.get(qid).and_then(Option::as_ref) else {
                    row.reason = IdentityReason::MissingEntity;
                    continue;
                };
                if entity.kind != IdentityKind::Building {
                    row.reason = IdentityReason::ConflictingClasses;
                    continue;
                }
                // Cross-check the original language by title against the same
                // entity; cross-language links are never searched independently.
                let site = IdentitySite::from(row.page.language);
                if !entity
                    .sitelinks
                    .iter()
                    .any(|link| link.site == site && Some(&link.title) == row.title.as_ref())
                {
                    row.reason = IdentityReason::BindingMismatch;
                    continue;
                }
                row.kind = entity.kind;
                row.reason = entity.reason;
                row.wikidata_lastrevid = entity.lastrevid;
                row.sitelinks = entity.sitelinks.clone();
                row.registry_claims = entity.registry_claims.clone();
                row.registry_conflicts = entity.registry_conflicts.clone();
            }
        }
    }
    Ok(IdentityReport {
        schema: "tomoai.reference-identity-leads/1",
        candidates,
        transport_attempts: calls.len(),
        calls,
        selected_qid: None,
        identity_verified: false,
        execution_authorized: false,
    })
}
#[cfg(test)]
mod page_alias_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn page_language_aliases_preserve_base_identity_and_optional_partial_result() {
        let response = json!({"continue":{"llcontinue":"1|fr","continue":"||"},"query":{"pages":[
            {"pageid":1,"ns":0,"title":"Example Gallery","pageprops":{"wikibase_item":"Q123"},
             "langlinks":[{"lang":"fr","title":"Galerie Exemple"},{"lang":"en","title":"Example Gallery"},{"lang":"xx","title":"Other"}]},
            {"pageid":2,"ns":0,"title":"Other Place","pageprops":{"wikibase_item":"Q999"}}
        ]}});
        let rows = page_rows(&response, &[1, 2]).unwrap();
        assert_eq!(rows[&1].item.as_deref(), Some("Q123"));
        assert_eq!(rows[&1].page_language_aliases.len(), 2);
        assert_eq!(rows[&1].page_aliases_more_not_requested, Some(true));
        assert!(rows[&2].page_language_aliases.is_empty());
        assert_eq!(rows[&2].item.as_deref(), Some("Q999"));
        let q = IdentityRequest(Query::Pages(WikiLanguage::Zh, vec![1]));
        assert!(q.params().contains(&("prop", "pageprops|langlinks".into())));
    }
    #[test]
    #[ignore = "actual frozen public Wikimedia same-page response, no network"]
    fn actual_wikimedia_page_response_retains_returned_aliases_without_p31() {
        let path =
            std::path::PathBuf::from(std::env::var_os("TOMOAI_WIKI_ALIAS_RESPONSE").unwrap());
        let raw = std::fs::read(path).unwrap();
        assert_eq!(
            digest(&raw),
            std::env::var("TOMOAI_WIKI_ALIAS_SHA").unwrap()
        );
        let v = strict_json_bounded(&raw, MAX_IDENTITY_RESPONSE_BYTES).unwrap();
        let page = &v["query"]["pages"][0];
        let id = page["pageid"].as_u64().unwrap();
        let rows = page_rows(&v, &[id]).unwrap();
        let row = &rows[&id];
        assert_eq!(row.page_aliases_more_not_requested, Some(false));
        assert_eq!(
            row.page_language_aliases
                .iter()
                .find(|a| a.language == WikiLanguage::Fr)
                .unwrap()
                .title,
            "Cité radieuse de Marseille"
        );
        assert_eq!(
            row.page_language_aliases
                .iter()
                .find(|a| a.language == WikiLanguage::Es)
                .unwrap()
                .title,
            "Unité d'Habitation de Marseille"
        );
        assert!(!row
            .page_language_aliases
            .iter()
            .any(|a| a.language == WikiLanguage::En));
    }
}
