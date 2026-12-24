//! One bounded secondary description from this session's fixed Wikipedia page.
//! Article text is untrusted public context, not survey evidence or permission.
use crate::{
    reference_identity::{
        IdentityCandidate, IdentityKind, IdentityReason, IdentityResponse, IdentitySite,
        IdentityTransportFailure, WikiLanguage, MAX_IDENTITY_RESPONSE_BYTES,
    },
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};

pub const MAX_IDENTITY_SUMMARY_CHARS: usize = 1200;
pub const IDENTITY_SUMMARY_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_PAGE_ID: u64 = 9_007_199_254_740_991;
fn bad(reason: &'static str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, reason)
}
fn wiki_host(language: WikiLanguage) -> &'static str {
    match language {
        WikiLanguage::Zh => "zh.wikipedia.org",
        WikiLanguage::En => "en.wikipedia.org",
        WikiLanguage::Fr => "fr.wikipedia.org",
        WikiLanguage::Nl => "nl.wikipedia.org",
        WikiLanguage::De => "de.wikipedia.org",
        WikiLanguage::Es => "es.wikipedia.org",
    }
}
fn qid(id: &str) -> bool {
    id.strip_prefix('Q').is_some_and(|n| {
        (1..=12).contains(&n.len()) && !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit())
    })
}
fn plain(s: &str) -> bool {
    !s.chars().any(|c| {
        (c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
            || matches!(c, '<' | '>' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    })
}
fn title(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 255 && plain(s) && !s.chars().any(char::is_control)
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentitySummaryRequest {
    language: WikiLanguage,
    page_id: u64,
}
impl IdentitySummaryRequest {
    pub fn endpoint(&self) -> &'static str {
        match self.language {
            WikiLanguage::Zh => "https://zh.wikipedia.org/w/api.php",
            WikiLanguage::En => "https://en.wikipedia.org/w/api.php",
            WikiLanguage::Fr => "https://fr.wikipedia.org/w/api.php",
            WikiLanguage::Nl => "https://nl.wikipedia.org/w/api.php",
            WikiLanguage::De => "https://de.wikipedia.org/w/api.php",
            WikiLanguage::Es => "https://es.wikipedia.org/w/api.php",
        }
    }
    /// Encode each parameter separately; no redirects, continuation or retry.
    pub fn params(&self) -> Vec<(&'static str, String)> {
        vec![
            ("action", "query".into()),
            ("pageids", self.page_id.to_string()),
            ("prop", "extracts|pageprops|info".into()),
            ("ppprop", "wikibase_item|disambiguation".into()),
            ("meta", "siteinfo".into()),
            ("siprop", "rightsinfo".into()),
            ("exintro", "1".into()),
            ("explaintext", "1".into()),
            ("exchars", MAX_IDENTITY_SUMMARY_CHARS.to_string()),
            ("exlimit", "1".into()),
            ("format", "json".into()),
            ("formatversion", "2".into()),
        ]
    }
}

pub trait IdentitySummaryTransport {
    /// Host-owned pinned HTTPS carrier. Enforce deadline and maximum response
    /// length during reading. Exactly one request, with no fallback or retry.
    fn get(
        &mut self,
        request: &IdentitySummaryRequest,
        deadline: Instant,
    ) -> std::result::Result<IdentityResponse, IdentityTransportFailure>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SummaryState {
    DescriptionAvailable,
    EmptyDescription,
    SiteLicenseUnconfirmed,
    PageMissing,
    PageBindingMismatch,
    InvalidResponse,
    HttpRejected,
    RateLimited,
    ServiceUnavailable,
    Timeout,
    TooLarge,
    Unavailable,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SummarySiteLicense {
    pub identifier: &'static str,
    pub canonical_url: &'static str,
    pub api_url: String,
    pub api_title: String,
    pub attribution_required: bool,
    pub share_alike_required: bool,
    pub site_declared_only: bool,
}
#[derive(Debug, Clone, Serialize)]
pub struct IdentitySummaryReport {
    pub schema: &'static str,
    pub state: SummaryState,
    pub language: WikiLanguage,
    pub page_id: u64,
    pub qid: String,
    pub page_title: String,
    pub page_citation: String,
    pub reported_latest_revision_id: Option<u64>,
    pub response_http_status: Option<u16>,
    pub response_bytes: Option<usize>,
    pub response_sha256: Option<String>,
    pub api_extract_bytes: Option<usize>,
    pub api_extract_sha256: Option<String>,
    pub locally_truncated: bool,
    pub intro_plaintext: Option<String>,
    pub site_license: Option<SummarySiteLicense>,
    pub source_kind: &'static str,
    pub description_verified: bool,
    pub as_built_measurement_verified: bool,
    pub legal_reuse_cleared: bool,
    pub model_authorized: bool,
    pub execution_authorized: bool,
    pub transport_attempts: usize,
}
fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect()
}
fn parse_license(value: &Value) -> Option<SummarySiteLicense> {
    let api_url = value["url"]
        .as_str()
        .filter(|url| url.len() <= 128 && url.is_ascii())?;
    let advertised = api_url.trim_end_matches('/');
    // Wikimedia NOC sets localized deed links (for example zhwiki's
    // canonical CC BY-SA 4 project link ends in /deed.zh). Recognize only
    // a bounded deed locale on the exact international CC license path.
    let advertised = match advertised.rsplit_once("/deed.") {
        Some((base, locale))
            if (2..=16).contains(&locale.len())
                && locale
                    .split('-')
                    .all(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_alphabetic())) =>
        {
            base
        }
        Some(_) => return None,
        None => advertised,
    };
    let title = value["text"]
        .as_str()
        .filter(|t| title(t) && t.len() <= 160)?;
    let (identifier, canonical_url) = match advertised {
        "http://creativecommons.org/licenses/by-sa/4.0"
        | "https://creativecommons.org/licenses/by-sa/4.0" => (
            "CC-BY-SA-4.0",
            "https://creativecommons.org/licenses/by-sa/4.0",
        ),
        "http://creativecommons.org/licenses/by-sa/3.0"
        | "https://creativecommons.org/licenses/by-sa/3.0" => (
            "CC-BY-SA-3.0",
            "https://creativecommons.org/licenses/by-sa/3.0",
        ),
        _ => return None,
    };
    Some(SummarySiteLicense {
        identifier,
        canonical_url,
        api_url: api_url.to_owned(),
        api_title: title.to_owned(),
        attribution_required: true,
        share_alike_required: true,
        site_declared_only: true,
    })
}
fn read_description(v: &Value, report: &mut IdentitySummaryReport) -> SummaryState {
    if v["error"]["code"]
        .as_str()
        .is_some_and(|s| matches!(s, "maxlag" | "ratelimited"))
    {
        return SummaryState::RateLimited;
    }
    if v.get("error").is_some() || v.get("continue").is_some() {
        return SummaryState::InvalidResponse;
    }
    let Some(rows) = v["query"]["pages"].as_array().filter(|x| x.len() == 1) else {
        return SummaryState::InvalidResponse;
    };
    let p = &rows[0];
    if p["pageid"].as_u64() != Some(report.page_id) {
        return SummaryState::PageBindingMismatch;
    }
    if p["missing"] == true {
        return SummaryState::PageMissing;
    }
    if p["ns"] != 0
        || p["title"].as_str() != Some(report.page_title.as_str())
        || p["pageprops"]["wikibase_item"].as_str() != Some(report.qid.as_str())
        || p["pageprops"].get("disambiguation").is_some()
    {
        return SummaryState::PageBindingMismatch;
    }
    let Some(revision) = p["lastrevid"]
        .as_u64()
        .filter(|n| (1..=MAX_PAGE_ID).contains(n))
    else {
        return SummaryState::InvalidResponse;
    };
    report.reported_latest_revision_id = Some(revision);
    report.site_license = parse_license(&v["query"]["rightsinfo"]);
    let Some(text) = p["extract"].as_str().filter(|s| plain(s)) else {
        return SummaryState::InvalidResponse;
    };
    report.api_extract_bytes = Some(text.len());
    report.api_extract_sha256 = Some(sha(text.as_bytes()));
    if report.site_license.is_none() {
        return SummaryState::SiteLicenseUnconfirmed;
    }
    if text.trim().is_empty() {
        return SummaryState::EmptyDescription;
    }
    let utf8_end = text
        .char_indices()
        .nth(MAX_IDENTITY_SUMMARY_CHARS)
        .map(|(i, _)| i);
    report.locally_truncated = utf8_end.is_some();
    report.intro_plaintext = Some(text[..utf8_end.unwrap_or(text.len())].to_owned());
    SummaryState::DescriptionAvailable
}

/// The selected candidate must come from the host's in-memory current identity
/// report. This API cannot take URLs, a query string, or a model-authored page.
pub fn resolve_identity_summary(
    candidate: &IdentityCandidate,
    transport: &mut impl IdentitySummaryTransport,
) -> Result<IdentitySummaryReport> {
    if candidate.kind != IdentityKind::Building
        || candidate.reason != IdentityReason::WikidataBuildingClass
        || candidate
            .wikidata_lastrevid
            .is_none_or(|n| !(1..=MAX_PAGE_ID).contains(&n))
        || !(1..=MAX_PAGE_ID).contains(&candidate.page.page_id)
    {
        return Err(bad("current compatible building identity lead required"));
    }
    let item = candidate
        .qid
        .as_deref()
        .filter(|s| qid(s))
        .ok_or_else(|| bad("same-entity QID required"))?;
    let page_title = candidate
        .title
        .as_deref()
        .filter(|s| title(s))
        .ok_or_else(|| bad("same-entity page title required"))?;
    let language = candidate.page.language;
    let site = IdentitySite::from(language);
    let mut origin = candidate.sitelinks.iter().filter(|link| link.site == site);
    if origin.next().map(|link| link.title.as_str()) != Some(page_title) || origin.next().is_some()
    {
        return Err(bad("page title not bound to the same-entity language"));
    }
    let page_id = candidate.page.page_id;
    let request = IdentitySummaryRequest { language, page_id };
    let mut report = IdentitySummaryReport {
        schema: "tomoai.reference-identity-summary/1",
        state: SummaryState::Unavailable,
        language,
        page_id,
        qid: item.to_owned(),
        page_title: page_title.to_owned(),
        page_citation: format!("https://{}/?curid={page_id}", wiki_host(language)),
        reported_latest_revision_id: None,
        response_http_status: None,
        response_bytes: None,
        response_sha256: None,
        api_extract_bytes: None,
        api_extract_sha256: None,
        locally_truncated: false,
        intro_plaintext: None,
        site_license: None,
        source_kind: "unverified_secondary_wikipedia_summary",
        description_verified: false,
        as_built_measurement_verified: false,
        legal_reuse_cleared: false,
        model_authorized: false,
        execution_authorized: false,
        transport_attempts: 1,
    };
    let deadline = Instant::now() + IDENTITY_SUMMARY_TIMEOUT;
    report.state = match transport.get(&request, deadline) {
        Err(e) => match e {
            IdentityTransportFailure::Timeout => SummaryState::Timeout,
            IdentityTransportFailure::TooLarge => SummaryState::TooLarge,
            IdentityTransportFailure::Unavailable => SummaryState::Unavailable,
        },
        Ok(res) => {
            report.response_http_status = Some(res.http_status);
            report.response_bytes = Some(res.body.len());
            if Instant::now() >= deadline {
                SummaryState::Timeout
            } else if res.body.len() > MAX_IDENTITY_RESPONSE_BYTES {
                SummaryState::TooLarge
            } else {
                report.response_sha256 = Some(sha(&res.body));
                match res.http_status {
                    429 => SummaryState::RateLimited,
                    503 => SummaryState::ServiceUnavailable,
                    200 => match strict_json_bounded(&res.body, MAX_IDENTITY_RESPONSE_BYTES) {
                        Ok(ref v) => read_description(v, &mut report),
                        Err(_) => SummaryState::InvalidResponse,
                    },
                    _ => SummaryState::HttpRejected,
                }
            }
        }
    };
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reference_identity::{IdentitySitelink, PageCandidate};
    use serde_json::json;

    fn candidate() -> IdentityCandidate {
        IdentityCandidate {
            page: PageCandidate {
                language: WikiLanguage::Nl,
                page_id: 1234,
            },
            title: Some("Voorbeeldhuis".into()),
            qid: Some("Q888".into()),
            kind: IdentityKind::Building,
            reason: IdentityReason::WikidataBuildingClass,
            sitelinks: vec![IdentitySitelink {
                site: IdentitySite::NlWiki,
                title: "Voorbeeldhuis".into(),
            }],
            registry_claims: vec![],
            registry_conflicts: vec![],
            wikidata_lastrevid: Some(567),
            page_language_aliases: vec![],
            page_aliases_more_not_requested: None,
            identity_verified: false,
        }
    }
    fn payload(extract: &str) -> Value {
        json!({"batchcomplete":true,"query":{
            "pages":[{"pageid":1234,"ns":0,"title":"Voorbeeldhuis","pageprops":{"wikibase_item":"Q888"},"lastrevid":6543,"extract":extract}],
            "rightsinfo":{"url":"https://creativecommons.org/licenses/by-sa/4.0/deed.zh","text":"CC BY-SA 4.0"}
        }})
    }
    struct Script {
        fixed: Option<std::result::Result<IdentityResponse, IdentityTransportFailure>>,
        requests: Vec<IdentitySummaryRequest>,
    }
    impl Script {
        fn payload(status: u16, body: Value) -> Self {
            Self {
                fixed: Some(Ok(IdentityResponse {
                    http_status: status,
                    body: serde_json::to_vec(&body).unwrap(),
                })),
                requests: vec![],
            }
        }
    }
    impl IdentitySummaryTransport for Script {
        fn get(
            &mut self,
            request: &IdentitySummaryRequest,
            deadline: Instant,
        ) -> std::result::Result<IdentityResponse, IdentityTransportFailure> {
            assert!(
                deadline > Instant::now()
                    && deadline.saturating_duration_since(Instant::now())
                        <= IDENTITY_SUMMARY_TIMEOUT
            );
            self.requests.push(request.clone());
            self.fixed.take().expect("single attempt")
        }
    }
    #[test]
    fn fixed_page_bounded_plaintext_source_hash_and_secondary_status() {
        let actual = "这是测试内容。\n窗与空间记录为二手资料。";
        let json = payload(actual);
        let mut t = Script::payload(200, json.clone());
        let r = resolve_identity_summary(&candidate(), &mut t).unwrap();
        assert_eq!(t.requests.len(), 1);
        let req = &t.requests[0];
        assert_eq!(req.endpoint(), "https://nl.wikipedia.org/w/api.php");
        for (k, v) in [
            ("pageids", "1234"),
            ("exintro", "1"),
            ("explaintext", "1"),
            ("exchars", "1200"),
            ("siprop", "rightsinfo"),
        ] {
            assert!(req.params().contains(&(k, v.to_owned())));
        }
        assert!(!req
            .params()
            .iter()
            .any(|(k, _)| matches!(*k, "titles" | "redirects" | "url")));
        assert_eq!(r.state, SummaryState::DescriptionAvailable);
        assert_eq!(r.intro_plaintext.as_deref(), Some(actual));
        assert_eq!(
            r.api_extract_sha256.as_deref(),
            Some(sha(actual.as_bytes()).as_str())
        );
        assert_eq!(
            r.response_sha256.as_deref(),
            Some(sha(&serde_json::to_vec(&json).unwrap()).as_str())
        );
        assert_eq!(r.api_extract_bytes, Some(actual.len()));
        assert_eq!(r.reported_latest_revision_id, Some(6543));
        assert_eq!(r.page_citation, "https://nl.wikipedia.org/?curid=1234");
        assert_eq!(r.qid, "Q888");
        let license = r.site_license.unwrap();
        assert!(license.site_declared_only);
        assert_eq!(
            license.api_url,
            "https://creativecommons.org/licenses/by-sa/4.0/deed.zh"
        );
        assert_eq!(
            license.canonical_url,
            "https://creativecommons.org/licenses/by-sa/4.0"
        );
        for bad in [
            "https://creativecommons.org/licenses/by-sa/4.0/deed.zh?next=other",
            "https://creativecommons.org/licenses/by-sa/4.0/deed.zh#anything",
            "https://creativecommons.org/licenses/by-sa/3.0/us/deed.en",
            "https://other.invalid/licenses/by-sa/4.0/deed.zh",
        ] {
            assert!(parse_license(&json!({"url":bad,"text":"CC BY-SA"})).is_none());
        }
        assert!(
            !r.description_verified && !r.as_built_measurement_verified && !r.legal_reuse_cleared
        );
        assert!(!r.model_authorized && !r.execution_authorized);
        let too_many = "窗".repeat(1202);
        let mut t = Script::payload(200, payload(&too_many));
        let r = resolve_identity_summary(&candidate(), &mut t).unwrap();
        assert!(r.locally_truncated);
        assert_eq!(r.intro_plaintext.unwrap().chars().count(), 1200);
        assert_eq!(r.api_extract_bytes, Some(too_many.len()));
    }

    #[test]
    fn wrong_subject_missing_disambiguation_malformed_or_missing_rights_rejected() {
        let mut bad_q = payload("test");
        bad_q["query"]["pages"][0]["pageprops"]["wikibase_item"] = json!("Q999");
        let mut wrong_ns = payload("test");
        wrong_ns["query"]["pages"][0]["ns"] = json!(6);
        let mut disambig = payload("test");
        disambig["query"]["pages"][0]["pageprops"]["disambiguation"] = json!("");
        let mut wrong_page = payload("test");
        wrong_page["query"]["pages"][0]["pageid"] = json!(2345);
        let mut no_license = payload("test");
        no_license["query"]["rightsinfo"] = Value::Null;
        let missing = json!({"query":{"pages":[{"pageid":1234,"missing":true}]}});
        for (body, expected) in [
            (bad_q, SummaryState::PageBindingMismatch),
            (wrong_ns, SummaryState::PageBindingMismatch),
            (disambig, SummaryState::PageBindingMismatch),
            (wrong_page, SummaryState::PageBindingMismatch),
            (payload("<img src=x />"), SummaryState::InvalidResponse),
            (payload(""), SummaryState::EmptyDescription),
            (no_license, SummaryState::SiteLicenseUnconfirmed),
            (missing, SummaryState::PageMissing),
        ] {
            let mut t = Script::payload(200, body);
            let r = resolve_identity_summary(&candidate(), &mut t).unwrap();
            assert_eq!(r.state, expected);
            assert!(r.intro_plaintext.is_none());
        }
        let mut not_building = candidate();
        not_building.kind = IdentityKind::Place;
        let mut t = Script {
            fixed: None,
            requests: vec![],
        };
        assert!(resolve_identity_summary(&not_building, &mut t).is_err());
        let mut wrong_origin = candidate();
        wrong_origin.sitelinks[0].title = "Wrong building".into();
        assert!(resolve_identity_summary(&wrong_origin, &mut t).is_err());
        assert!(t.requests.is_empty());
    }
    #[test]
    fn no_retry_on_timeout_rate_limit_service_error_or_response_size() {
        for (code, expected) in [
            (429, SummaryState::RateLimited),
            (503, SummaryState::ServiceUnavailable),
            (404, SummaryState::HttpRejected),
        ] {
            let mut t = Script::payload(code, json!({}));
            let r = resolve_identity_summary(&candidate(), &mut t).unwrap();
            assert_eq!(r.state, expected);
            assert_eq!(t.requests.len(), 1);
            assert!(r.intro_plaintext.is_none());
        }
        for (res, expected) in [
            (
                Err(IdentityTransportFailure::Timeout),
                SummaryState::Timeout,
            ),
            (
                Ok(IdentityResponse {
                    http_status: 200,
                    body: vec![b'a'; MAX_IDENTITY_RESPONSE_BYTES + 1],
                }),
                SummaryState::TooLarge,
            ),
            (
                Ok(IdentityResponse {
                    http_status: 200,
                    body: br#"{"query":{},"query":{}}"#.to_vec(),
                }),
                SummaryState::InvalidResponse,
            ),
        ] {
            let mut t = Script {
                fixed: Some(res),
                requests: vec![],
            };
            let r = resolve_identity_summary(&candidate(), &mut t).unwrap();
            assert_eq!(r.state, expected);
            assert_eq!(t.requests.len(), 1);
            assert!(r.intro_plaintext.is_none());
        }
    }

    #[test]
    #[ignore = "live public Wikipedia requires explicitly pinned public carrier"]
    fn public_live_fixed_wikipedia_description() {
        use crate::reference_identity::resolve_identity;
        use crate::reference_identity_transport::PinnedIdentityTransport;
        use std::path::PathBuf;
        let curl =
            PathBuf::from(std::env::var_os("TOMOAI_PUBLIC_IDENTITY_CURL").expect("operator curl"));
        let sha = std::env::var("TOMOAI_PUBLIC_IDENTITY_CURL_SHA256").expect("operator pin");
        let mut carrier = PinnedIdentityTransport::new(&curl, &sha).expect("pinned public carrier");
        let observed = resolve_identity(
            &[PageCandidate {
                language: WikiLanguage::Zh,
                page_id: 1048014,
            }],
            &mut carrier,
        )
        .unwrap();
        let selected = &observed.candidates[0];
        assert_eq!(
            selected.kind,
            IdentityKind::Building,
            "identity precursor unavailable: {:?}",
            observed.calls
        );
        let r = resolve_identity_summary(selected, &mut carrier).unwrap();
        // Print numeric/digest evidence only, not a long verbatim extract.
        println!(
            "{}",
            json!({"status":r.state,"page_id":r.page_id,"qid":r.qid,
            "http":r.response_http_status,"bytes":r.response_bytes,"sha256":r.response_sha256,
            "revision":r.reported_latest_revision_id,"extract_sha256":r.api_extract_sha256,
            "intro_chars":r.intro_plaintext.as_ref().map(|x|x.chars().count()),"license":r.site_license,
            "attempts":r.transport_attempts})
        );
        assert_eq!(r.state, SummaryState::DescriptionAvailable);
        assert_eq!(r.response_http_status, Some(200));
        assert_eq!(r.qid, "Q914231");
        assert_eq!(r.transport_attempts, 1);
        assert!(r.intro_plaintext.is_some() && !r.description_verified && !r.model_authorized);
    }
}
