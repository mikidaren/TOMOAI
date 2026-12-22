use serde_json::{json, Value};
use std::{collections::VecDeque, time::Instant};
use tomoai_core::reference_identity::{
    resolve_identity, IdentityCallStatus, IdentityKind, IdentityReason, IdentityRequest,
    IdentityResponse, IdentitySite, IdentityTransport, IdentityTransportFailure, PageCandidate,
    RegistryKind, WikiLanguage, MAX_IDENTITY_CALLS, MAX_IDENTITY_RESPONSE_BYTES,
};

type FakeReply = Result<IdentityResponse, IdentityTransportFailure>;
#[derive(Default)]
struct Fake {
    scripted: VecDeque<FakeReply>,
    requests: Vec<IdentityRequest>,
    first_deadline: Option<Instant>,
}
impl Fake {
    fn json(mut self, v: Value) -> Self {
        self.scripted.push_back(Ok(IdentityResponse {
            http_status: 200,
            body: serde_json::to_vec(&v).unwrap(),
        }));
        self
    }
    fn raw(mut self, status: u16, body: Vec<u8>) -> Self {
        self.scripted.push_back(Ok(IdentityResponse {
            http_status: status,
            body,
        }));
        self
    }
}
impl IdentityTransport for Fake {
    fn get(&mut self, request: &IdentityRequest, deadline: Instant) -> FakeReply {
        assert!(deadline > Instant::now());
        assert_eq!(*self.first_deadline.get_or_insert(deadline), deadline);
        self.requests.push(request.clone());
        self.scripted
            .pop_front()
            .expect("no extra transport or retry")
    }
}
fn page(language: WikiLanguage, page_id: u64) -> PageCandidate {
    PageCandidate { language, page_id }
}
fn page_response(rows: Vec<Value>) -> Value {
    json!({"query":{"pages":rows}})
}
fn row(id: u64, title: &str, item: &str) -> Value {
    json!({"pageid":id,"ns":0,"title":title,"pageprops":{"wikibase_item":item}})
}
fn claim(property: &str, value: Value, rank: &str) -> Value {
    json!({"rank":rank,"mainsnak":{"property":property,"snaktype":"value","datavalue":{"value":value}}})
}
fn item(id: &str) -> Value {
    json!({"id":id,"entity-type":"item","numeric-id":id[1..].parse::<u64>().unwrap()})
}
fn class(id: &str) -> Value {
    claim("P31", item(id), "normal")
}
fn entity(qid: &str, links: Value, claims: Value) -> Value {
    json!({"id":qid,"type":"item","lastrevid":333,"sitelinks":links,"claims":claims})
}
fn class_response(qid: &str, classes: &[&str]) -> Value {
    let statements = classes
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let mut row = class(c);
            row["id"] = json!(format!("{qid}${i:04x}"));
            row
        })
        .collect::<Vec<_>>();
    json!({"claims":{"P31":statements}})
}
fn one_entity(zh: &str, classes: Vec<Value>) -> Value {
    json!({"success":1,"entities":{"Q101":entity("Q101",json!({"zhwiki":{"site":"zhwiki","title":zh}}),
        json!({"P31":classes}))}})
}

#[test]
fn links_are_same_entity_and_building_is_not_first_or_certified() {
    let building = entity(
        "Q101",
        json!({
            "zhwiki":{"site":"zhwiki","title":"示范住宅","url":"https://untrusted.invalid/"},
            "enwiki":{"site":"enwiki","title":"Example House"},
            "nlwiki":{"site":"nlwiki","title":"Voorbeeldhuis"},
            "commonswiki":{"site":"commonswiki","title":"Category:Example House"}
        }),
        json!({
            "P31":[class("Q3947")],
            "P757":[claim("P757",json!("999999"),"normal"),claim("P757",json!("999999"),"normal"),
                claim("P757",json!("999998"),"deprecated"),claim("P757",json!("999997-001"),"normal")],
            "P359":[claim("P359",json!("12345678"),"preferred")],
            "P1216":[claim("P1216",json!("1234567"),"normal"),claim("P1216",json!("7654321"),"normal")],
            "P856":[claim("P856",json!("https://untrusted.invalid/path"),"normal")]
        }),
    );
    let mut t = Fake::default()
        .json(page_response(vec![row(21,"示范住宅","Q101"), row(11,"虚构城","Q102"),
            json!({"pageid":17,"ns":0,"title":"建筑（消歧义）","pageprops":{"disambiguation":"","wikibase_item":"Q999"}}),
            row(30,"不明","Q103")]))
        .json(page_response(vec![row(14,"Example House","Q101")]))
        .json(class_response("Q101",&["Q3947"]))
        .json(class_response("Q102",&["Q515"]))
        .json(class_response("Q103",&["Q33506"]))
        .json(json!({"success":1,"entities":{"Q101":building}}));
    let result = resolve_identity(
        &[
            page(WikiLanguage::Zh, 11),
            page(WikiLanguage::Zh, 17),
            page(WikiLanguage::Zh, 21),
            page(WikiLanguage::Zh, 30),
            page(WikiLanguage::En, 14),
        ],
        &mut t,
    )
    .unwrap();
    assert!(t.scripted.is_empty());
    assert_eq!(result.transport_attempts, 6);
    assert_eq!(
        t.requests[0].endpoint(),
        "https://zh.wikipedia.org/w/api.php"
    );
    assert_eq!(
        t.requests[1].endpoint(),
        "https://en.wikipedia.org/w/api.php"
    );
    assert_eq!(
        t.requests[2].endpoint(),
        "https://www.wikidata.org/w/api.php"
    );
    assert_eq!(
        t.requests[5]
            .params()
            .iter()
            .find(|x| x.0 == "ids")
            .unwrap()
            .1,
        "Q101"
    );
    assert_eq!(
        result.candidates.iter().map(|x| x.kind).collect::<Vec<_>>(),
        [
            IdentityKind::Place,
            IdentityKind::Disambiguation,
            IdentityKind::Building,
            IdentityKind::Unknown,
            IdentityKind::Building
        ]
    );
    let b = &result.candidates[2];
    assert!(b
        .sitelinks
        .iter()
        .any(|l| l.site == IdentitySite::NlWiki && l.title == "Voorbeeldhuis"));
    assert!(b
        .sitelinks
        .iter()
        .any(|l| l.site == IdentitySite::Commons && l.title == "Category:Example House"));
    assert_eq!(b.sitelinks, result.candidates[4].sitelinks);
    assert_eq!(b.wikidata_lastrevid, Some(333));
    assert_eq!(b.registry_claims.len(), 4);
    assert!(b
        .registry_claims
        .iter()
        .any(|c| c.registry == RegistryKind::UnescoWorldHeritage && c.identifier == "999999"));
    assert_eq!(
        b.registry_conflicts,
        [RegistryKind::NationalHeritageListEngland]
    );
    assert!(!serde_json::to_string(&result)
        .unwrap()
        .contains("untrusted.invalid"));
    assert!(
        result.selected_qid.is_none() && !result.identity_verified && !result.execution_authorized
    );
    assert!(result.candidates.iter().all(|c| !c.identity_verified));
    assert!(result
        .calls
        .iter()
        .all(|c| c.response_sha256.as_ref().unwrap().len() == 64));
}

#[test]
fn scope_tampering_and_unknown_types_fail_closed() {
    let p = [page(WikiLanguage::Zh, 21)];
    let mut m = Fake::default()
        .json(page_response(vec![row(21, "示范住宅", "Q101")]))
        .json(class_response("Q101", &["Q3947"]))
        .json(one_entity("另一座同名建筑", vec![class("Q3947")]));
    let r = resolve_identity(&p, &mut m).unwrap();
    assert_eq!(r.candidates[0].reason, IdentityReason::BindingMismatch);
    assert!(r.candidates[0].sitelinks.is_empty() && r.candidates[0].registry_claims.is_empty());
    let mut c = Fake::default()
        .json(page_response(vec![row(21, "示范住宅", "Q101")]))
        .json(class_response("Q101", &["Q3947", "Q515"]));
    assert_eq!(
        resolve_identity(&p, &mut c).unwrap().candidates[0].reason,
        IdentityReason::ConflictingClasses
    );
    let mut other = Fake::default().json(page_response(vec![row(99, "私图", "Q999")]));
    assert_eq!(
        resolve_identity(&p, &mut other).unwrap().calls[0].status,
        IdentityCallStatus::InvalidResponse
    );
    let mut injected = Fake::default().json(page_response(vec![row(
        21,
        "示范住宅",
        "Q101|https://other.invalid",
    )]));
    assert_eq!(
        resolve_identity(&p, &mut injected)
            .unwrap()
            .transport_attempts,
        1
    );
    let mut no_id = Fake::default().json(page_response(vec![
        json!({"pageid":21,"ns":0,"title":"无条目"}),
    ]));
    assert_eq!(
        resolve_identity(&p, &mut no_id).unwrap().candidates[0].reason,
        IdentityReason::NoWikidataItem
    );
    let mut mismatch = Fake::default()
        .json(page_response(vec![row(21, "示范住宅", "Q101")]))
        .json(class_response("Q101", &["Q3947"]))
        .json(json!({"success":1,"entities":{"Q101":entity("Q102",json!({}),json!({}))}}));
    let r = resolve_identity(&p, &mut mismatch).unwrap();
    assert_eq!(r.calls[2].status, IdentityCallStatus::InvalidResponse);
    assert!(r.candidates[0].sitelinks.is_empty());
    let mut graft = Fake::default()
        .json(page_response(vec![row(21, "示范住宅", "Q101")]))
        .json(class_response("Q102", &["Q3947"]));
    let r = resolve_identity(&p, &mut graft).unwrap();
    assert_eq!(r.calls[1].status, IdentityCallStatus::InvalidResponse);
    assert_eq!(r.transport_attempts, 2);
    assert_eq!(r.candidates[0].kind, IdentityKind::Unknown);
    let mut changed = Fake::default()
        .json(page_response(vec![row(21, "示范住宅", "Q101")]))
        .json(class_response("Q101", &["Q3947"]))
        .json(one_entity("示范住宅", vec![class("Q515")]));
    let r = resolve_identity(&p, &mut changed).unwrap();
    assert_eq!(r.candidates[0].reason, IdentityReason::ConflictingClasses);
    assert!(r.candidates[0].registry_claims.is_empty());
}

#[test]
fn bounds_and_throttling_use_no_retry_or_followup() {
    let p = [page(WikiLanguage::Zh, 21), page(WikiLanguage::En, 14)];
    let mut trap = Fake::default();
    let too_many = [
        page(WikiLanguage::Zh, 21),
        page(WikiLanguage::En, 14),
        page(WikiLanguage::Nl, 5),
        page(WikiLanguage::Fr, 7),
    ];
    for input in [
        &[][..],
        &[p[0], p[0]][..],
        &[page(WikiLanguage::Zh, 0)][..],
        &too_many[..],
    ] {
        assert!(resolve_identity(input, &mut trap).is_err());
    }
    assert!(trap.requests.is_empty());
    let mut limited = Fake::default().raw(429, vec![]);
    let r = resolve_identity(&p, &mut limited).unwrap();
    assert_eq!(r.calls[0].status, IdentityCallStatus::RateLimited);
    assert_eq!(r.transport_attempts, 1);
    let mut capped = Fake::default().raw(200, vec![b'a'; MAX_IDENTITY_RESPONSE_BYTES + 1]);
    let r = resolve_identity(&p[..1], &mut capped).unwrap();
    assert_eq!(r.calls[0].status, IdentityCallStatus::TooLarge);
    assert!(r.calls[0].response_sha256.is_none());
    let mut corrupt = Fake::default().raw(200, br#"{"query":{"pages":[]},"query":{}}"#.to_vec());
    assert_eq!(
        resolve_identity(&p[..1], &mut corrupt).unwrap().calls[0].status,
        IdentityCallStatus::InvalidResponse
    );
    let mut deadline = Fake::default();
    deadline
        .scripted
        .push_back(Err(IdentityTransportFailure::Timeout));
    assert_eq!(
        resolve_identity(&p, &mut deadline)
            .unwrap()
            .transport_attempts,
        1
    );
    assert_eq!(MAX_IDENTITY_CALLS, 9);
}

/// Public end-to-end control, never run by the default offline test suite.
/// Run with the already-approved local absolute curl path and its SHA-256.
/// The durable public identifiers below are expected test evidence only.
#[test]
#[ignore = "live public Wikimedia metadata GETs; requires explicit pinned carrier"]
fn public_live_cross_language_identity_receipt() {
    use std::path::PathBuf;
    use tomoai_core::reference_identity_transport::PinnedIdentityTransport;
    let curl =
        PathBuf::from(std::env::var_os("TOMOAI_PUBLIC_IDENTITY_CURL").expect("operator curl"));
    let sha = std::env::var("TOMOAI_PUBLIC_IDENTITY_CURL_SHA256").expect("operator pin");
    let mut carrier = PinnedIdentityTransport::new(&curl, &sha).expect("pinned public carrier");
    // Original public search returned a province and city before the actual
    // building. These are fixed readback controls, not resolver ranking rules.
    let report = resolve_identity(
        &[
            page(WikiLanguage::Zh, 508881),
            page(WikiLanguage::Zh, 272109),
            page(WikiLanguage::Zh, 1048014),
        ],
        &mut carrier,
    )
    .expect("public identity workflow");
    println!("{}", serde_json::to_string(&report).unwrap());
    assert_eq!(report.transport_attempts, 5);
    assert!(report.calls.iter().all(|c| c.http_status == Some(200)));
    assert!(report.candidates[..2]
        .iter()
        .all(|c| c.kind == IdentityKind::Place));
    let building = &report.candidates[2];
    assert_eq!(building.qid.as_deref(), Some("Q914231"));
    assert_eq!(building.kind, IdentityKind::Building);
    assert!(building
        .sitelinks
        .iter()
        .any(|l| l.site == IdentitySite::NlWiki && l.title == "Rietveld Schröderhuis"));
    assert!(building
        .registry_claims
        .iter()
        .any(|c| c.registry == RegistryKind::UnescoWorldHeritage && c.identifier == "965"));
    assert!(building
        .registry_claims
        .iter()
        .any(|c| c.registry == RegistryKind::DutchNationalMonument && c.identifier == "18329"));
    assert!(report.selected_qid.is_none() && !report.identity_verified);
}
