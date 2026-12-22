//! Bounded public authority catalog: leads, never identity or geometry proof.
use crate::{
    request::strict_json_bounded_depth,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
pub const MAX_BYTES: usize = 256 * 1024;
pub const ROWS: usize = 5;
pub const TIMEOUT_SECONDS: u64 = 15;
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Unesco,
    Crossref,
}
#[derive(Debug, Clone)]
pub struct CatalogRequest {
    provider: Provider,
    name: String,
    country: Option<String>,
}
const LANG_FIELDS: &[&str] = &[
    "name_en", "name_fr", "name_es", "name_ru", "name_ar", "name_zh",
];
fn bad(s: &'static str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn text(s: &str, max: usize) -> bool {
    !s.trim().is_empty()
        && s.len() <= max
        && !s.chars().any(|c| {
            c.is_control() || matches!(c,'<'|'>'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
}
fn country(s: &str) -> bool {
    s.len() == 2 && s.bytes().all(|b| b.is_ascii_uppercase())
}
fn digits(s: &str, cap: usize) -> bool {
    (1..=cap).contains(&s.len()) && !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit())
}
fn doi(s: &str) -> Option<String> {
    let (a, b) = s.strip_prefix("10.")?.split_once('/')?;
    ((4..=9).contains(&a.len())
        && a.bytes().all(|x| x.is_ascii_digit())
        && s.len() <= 200
        && !b.is_empty()
        && b.bytes()
            .all(|x| x.is_ascii_alphanumeric() || b"-._/():;[]".contains(&x)))
    .then(|| s.to_ascii_lowercase())
}
impl CatalogRequest {
    /// Host must check this is an already-admitted public NAME, never the prompt.
    pub fn new(provider: Provider, name: &str, country_hint: Option<&str>) -> Result<Self> {
        let n = name.trim();
        if !text(n, 180)
            || n.chars().count() > 80
            || n.contains([
                '"', '\\', '/', '%', '@', '?', '#', ':', ';', '=', '|', '&', '{', '}',
            ])
            || country_hint.is_some_and(|c| !country(c))
        {
            return Err(bad("public name or country out of catalog profile"));
        }
        Ok(Self {
            provider,
            name: n.into(),
            country: country_hint.map(str::to_owned),
        })
    }
    pub fn endpoint(&self) -> &'static str {
        match self.provider {
            Provider::Unesco => {
                "https://data.unesco.org/api/explore/v2.1/catalog/datasets/whc001/records"
            }
            Provider::Crossref => "https://api.crossref.org/works",
        }
    }
    /// Host encodes each parameter, no model supplied expressions/URL/redirect.
    pub fn params(&self) -> Vec<(&'static str, String)> {
        match self.provider {
            Provider::Unesco => vec![
                (
                    "where",
                    // Explore API v2.1 search() is a bounded fuzzy title lookup;
                    // its output remains a set of unverified candidates.
                    // https://help.opendatasoft.com/apis/ods-explore-v2/explore_v2.1.html
                    format!(r#"search({}, "{}")"#, LANG_FIELDS.join(","), self.name),
                ),
                (
                    "select",
                    format!(
                        "id_no,iso_codes,components_count,category_id,date_end,{}",
                        LANG_FIELDS.join(",")
                    ),
                ),
                ("limit", ROWS.to_string()),
            ],
            Provider::Crossref => vec![
                ("query.bibliographic", self.name.clone()),
                ("rows", ROWS.to_string()),
                ("select", "DOI,title,issued,type,relation".into()),
            ],
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CatalogId {
    UnescoProperty { property: String },
    CrossrefWork { doi: String },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScopeHint {
    ParentProperty,
    PropertyComponentUnresolved,
    ScholarlyEditionUnverified,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalityHint {
    Unchecked,
    CountryMatches,
    DifferentCountry,
}
#[derive(Debug, Serialize)]
pub struct Candidate {
    pub id: CatalogId,
    pub titles: Vec<String>,
    pub official_country_codes: Vec<String>,
    pub locality: LocalityHint,
    pub scope: ScopeHint,
    pub issued_year: Option<u64>,
    pub record_type: Option<String>,
    pub related_version_dois: Vec<String>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogState {
    Leads,
    NoResults,
    RateLimited,
    ServiceUnavailable,
    RejectedHttp,
    InvalidBody,
    TooLarge,
}
#[derive(Debug, Serialize)]
pub struct CatalogReport {
    pub schema: &'static str,
    pub provider: Provider,
    pub state: CatalogState,
    pub http_status: u16,
    pub response_bytes: usize,
    pub response_sha256: Option<String>,
    pub reported_total: Option<u64>,
    pub candidates: Vec<Candidate>,
    pub identity_verified: bool,
    pub rights_verified: bool,
    pub geometry_verified: bool,
    pub model_authorized: bool,
    pub source_bytes_acquired: bool,
}
fn parse_rows(req: &CatalogRequest, v: &Value) -> Option<(u64, Vec<Candidate>)> {
    let (total, rows) = match req.provider {
        Provider::Unesco => (v["total_count"].as_u64()?, v["results"].as_array()?),
        Provider::Crossref if v["status"] == "ok" && v["message-type"] == "work-list" => (
            v["message"]["total-results"].as_u64()?,
            v["message"]["items"].as_array()?,
        ),
        _ => return None,
    };
    if rows.len() > ROWS || total < rows.len() as u64 {
        return None;
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for row in rows {
        match req.provider {
            Provider::Unesco => {
                let id = row["id_no"].as_str().filter(|s| digits(s, 12))?;
                if !seen.insert(id.to_owned()) {
                    return None;
                }
                if row["category_id"].as_u64()? != 1
                    || !row.get("date_end").is_some_and(Value::is_null)
                {
                    continue;
                }
                let titles: Vec<_> = LANG_FIELDS
                    .iter()
                    .filter_map(|f| row[*f].as_str().filter(|s| text(s, 400)).map(str::to_owned))
                    .collect();
                if titles.is_empty() {
                    return None;
                }
                let cc = row["iso_codes"].as_array().filter(|v| v.len() <= 64)?;
                let countries: Vec<_> = cc
                    .iter()
                    .map(|v| v.as_str().filter(|s| country(s)).map(str::to_owned))
                    .collect::<Option<_>>()?;
                let locality = match req.country.as_ref() {
                    None => LocalityHint::Unchecked,
                    Some(_) if countries.is_empty() => LocalityHint::Unchecked,
                    Some(c) if countries.contains(c) => LocalityHint::CountryMatches,
                    Some(_) => LocalityHint::DifferentCountry,
                };
                let scope = if row["components_count"].as_u64().is_some_and(|n| n > 1) {
                    ScopeHint::ParentProperty
                } else {
                    ScopeHint::PropertyComponentUnresolved
                };
                out.push(Candidate {
                    id: CatalogId::UnescoProperty {
                        property: id.into(),
                    },
                    titles,
                    official_country_codes: countries,
                    locality,
                    scope,
                    issued_year: None,
                    record_type: None,
                    related_version_dois: vec![],
                });
            }
            Provider::Crossref => {
                let id = doi(row["DOI"].as_str()?)?;
                if !seen.insert(id.clone()) {
                    return None;
                }
                let ts = row["title"]
                    .as_array()
                    .filter(|a| (1..=4).contains(&a.len()))?;
                let titles = ts
                    .iter()
                    .map(|v| v.as_str().filter(|s| text(s, 400)).map(str::to_owned))
                    .collect::<Option<_>>()?;
                let year = row
                    .pointer("/issued/date-parts/0/0")
                    .and_then(Value::as_u64)
                    .filter(|y| (1000..=3000).contains(y));
                let kind = row["type"]
                    .as_str()
                    .filter(|s| text(s, 60))
                    .map(str::to_owned);
                let mut related = BTreeSet::new();
                for rel in [
                    "is-version-of",
                    "has-version",
                    "is-preprint-of",
                    "has-preprint",
                ] {
                    if let Some(v) = row["relation"].get(rel) {
                        for r in v.as_array().filter(|a| a.len() <= 10)? {
                            if r["id-type"] == "doi" {
                                let key = doi(r["id"].as_str()?)?;
                                if key != id {
                                    related.insert(key);
                                }
                            }
                        }
                    }
                }
                out.push(Candidate {
                    id: CatalogId::CrossrefWork { doi: id },
                    titles,
                    official_country_codes: vec![],
                    locality: LocalityHint::Unchecked,
                    scope: ScopeHint::ScholarlyEditionUnverified,
                    issued_year: year,
                    record_type: kind,
                    related_version_dois: related.into_iter().collect(),
                });
            }
        }
    }
    Some((total, out))
}
pub fn parse_catalog(req: &CatalogRequest, http_status: u16, raw: &[u8]) -> CatalogReport {
    let mut r = CatalogReport {
        schema: "tomoai.reference-authority-catalog/1",
        provider: req.provider,
        state: CatalogState::InvalidBody,
        http_status,
        response_bytes: raw.len(),
        response_sha256: None,
        reported_total: None,
        candidates: vec![],
        identity_verified: false,
        rights_verified: false,
        geometry_verified: false,
        model_authorized: false,
        source_bytes_acquired: false,
    };
    if raw.len() > MAX_BYTES {
        r.state = CatalogState::TooLarge;
        return r;
    }
    r.response_sha256 = Some(
        Sha256::digest(raw)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
    );
    r.state = match http_status {
        429 => CatalogState::RateLimited,
        503 => CatalogState::ServiceUnavailable,
        200 => {
            if let Ok(v) = strict_json_bounded_depth(raw, MAX_BYTES, 24) {
                if let Some((n, c)) = parse_rows(req, &v) {
                    r.reported_total = Some(n);
                    r.candidates = c;
                }
            }
            if r.reported_total.is_none() {
                CatalogState::InvalidBody
            } else if r.candidates.is_empty() {
                CatalogState::NoResults
            } else {
                CatalogState::Leads
            }
        }
        _ => CatalogState::RejectedHttp,
    };
    r
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn bytes(v: Value) -> Vec<u8> {
        serde_json::to_vec(&v).unwrap()
    }
    #[test]
    fn same_name_keeps_country_and_parent_scope_but_never_chooses() {
        let req = CatalogRequest::new(Provider::Unesco, "同名公馆", Some("NL")).unwrap();
        let body = bytes(json!({"total_count":2,"results":[
   {"id_no":"101","name_zh":"同名公馆","name_en":"Shared name","iso_codes":["NL"],"components_count":4,"category_id":1,"date_end":null},
   {"id_no":"202","name_zh":"同名公馆","iso_codes":["BE"],"components_count":1,"category_id":1,"date_end":null}]}));
        let r = parse_catalog(&req, 200, &body);
        assert_eq!(r.state, CatalogState::Leads);
        assert_eq!(r.candidates[0].locality, LocalityHint::CountryMatches);
        assert_eq!(r.candidates[0].scope, ScopeHint::ParentProperty);
        assert_eq!(r.candidates[1].locality, LocalityHint::DifferentCountry);
        assert_eq!(
            r.candidates[1].scope,
            ScopeHint::PropertyComponentUnresolved
        );
        assert!(
            !r.identity_verified
                && !r.rights_verified
                && !r.geometry_verified
                && !r.model_authorized
                && !r.source_bytes_acquired
        );
        let compound = bytes(
            json!({"total_count":1,"results":[{"id_no":"101-003","name_zh":"同名公馆","iso_codes":["NL"],"category_id":1,"date_end":null}]}),
        );
        assert_eq!(
            parse_catalog(&req, 200, &compound).state,
            CatalogState::InvalidBody
        );
    }
    #[test]
    fn doi_versions_distinct_license_and_link_are_not_promoted() {
        let req = CatalogRequest::new(Provider::Crossref, "Cité et maison", None).unwrap();
        let body = bytes(
            json!({"status":"ok","message-type":"work-list","message":{"total-results":2,"items":[
    {"DOI":"10.1234/old","title":["Same article"],"type":"posted-content","relation":{"is-preprint-of":[{"id-type":"doi","id":"10.1234/Final"}]},"license":[{"URL":"https://example.invalid/license"}]},
    {"DOI":"10.1234/final","title":["Same article"],"type":"journal-article","issued":{"date-parts":[[2022,2]]},"link":[{"URL":"https://example.invalid/full.pdf"}]}]}}),
        );
        let r = parse_catalog(&req, 200, &body);
        assert_eq!(r.candidates.len(), 2);
        assert_ne!(r.candidates[0].id, r.candidates[1].id);
        assert_eq!(r.candidates[0].related_version_dois, ["10.1234/final"]);
        assert_eq!(r.candidates[1].issued_year, Some(2022));
        assert!(!r.rights_verified && !r.source_bytes_acquired && !r.geometry_verified);
        assert!(!serde_json::to_string(&r)
            .unwrap()
            .contains("example.invalid"));
    }
    #[test]
    fn rejects_unbounded_inputs_and_malformed_metadata() {
        let req = CatalogRequest::new(Provider::Unesco, "日本の建築 — test", None).unwrap();
        assert!(req
            .params()
            .iter()
            .any(|(k, v)| *k == "where" && v.contains("日本の建築 — test")));
        for name in [
            "https://example.invalid/foo",
            "X\" OR id_no = \"Z",
            "X/Y",
            "X\\Y",
        ] {
            assert!(CatalogRequest::new(Provider::Unesco, name, None).is_err());
        }
        assert_eq!(
            parse_catalog(&req, 503, b"unavailable").state,
            CatalogState::ServiceUnavailable
        );
        assert_eq!(
            parse_catalog(&req, 429, b"rate").state,
            CatalogState::RateLimited
        );
        assert_eq!(
            parse_catalog(&req, 200, &vec![0; MAX_BYTES + 1]).state,
            CatalogState::TooLarge
        );
        assert_eq!(
            parse_catalog(
                &req,
                200,
                br#"{"total_count":0,"total_count":2,"results":[]}"#
            )
            .state,
            CatalogState::InvalidBody
        );
        let over = bytes(json!({"total_count":6,"results":[{},{},{},{},{},{}]}));
        assert_eq!(
            parse_catalog(&req, 200, &over).state,
            CatalogState::InvalidBody
        );
    }
}
