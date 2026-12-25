//! Bounded Wikimedia Commons metadata for a host's current identity candidate.
//! A category is a retrieval lead, not proof of depiction, date, or rights.
use crate::{
    commons_image,
    reference_identity::{
        IdentityCandidate, IdentityKind, IdentityReason, IdentityResponse, IdentitySite,
        IdentityTransportFailure, MAX_IDENTITY_RESPONSE_BYTES,
    },
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};

pub const MAX_CATEGORY_FILES: usize = 8;
pub const MAX_IMAGEINFO_BATCH: usize = 3;
pub const MAX_MEDIA_METADATA_CALLS: usize = 1 + MAX_CATEGORY_FILES.div_ceil(MAX_IMAGEINFO_BATCH);
pub const MEDIA_METADATA_TIMEOUT: Duration = Duration::from_secs(45);
const MAX_PAGE_ID: u64 = 9_007_199_254_740_991;
const ENDPOINT: &str = "https://commons.wikimedia.org/w/api.php";

fn bad(message: &'static str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, message)
}
fn safe_text(s: &str) -> bool {
    s.len() <= 240 && !s.trim().is_empty() && !s.chars().any(|c| {
        c.is_control() || matches!(c,'<'|'>'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
    })
}
fn category_title(title: &str) -> bool {
    title.strip_prefix("Category:").is_some_and(|name| {
        safe_text(title)
            && name.trim() == name
            && !name.is_empty()
            && !name.contains([':', '/', '\\', '@', '?', '#', '%', '[', ']', '{', '}', '|'])
    })
}
fn qid(id: &str) -> bool {
    id.strip_prefix('Q').is_some_and(|n| {
        (1..=12).contains(&n.len()) && !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit())
    })
}
fn file_title(name: &str) -> bool {
    safe_text(name)
        && name
            .strip_prefix("File:")
            .is_some_and(|s| !s.trim().is_empty())
}
pub(crate) fn selected_category(candidate: &IdentityCandidate) -> Result<(&str, &str)> {
    if candidate.kind != IdentityKind::Building
        || candidate.reason != IdentityReason::WikidataBuildingClass
        || candidate
            .wikidata_lastrevid
            .is_none_or(|n| !(1..=MAX_PAGE_ID).contains(&n))
        || !(1..=MAX_PAGE_ID).contains(&candidate.page.page_id)
    {
        return Err(bad("current building identity lead required"));
    }
    let originating_site = IdentitySite::from(candidate.page.language);
    let mut original = candidate
        .sitelinks
        .iter()
        .filter(|link| link.site == originating_site);
    if original.next().map(|link| &link.title) != candidate.title.as_ref()
        || candidate
            .title
            .as_ref()
            .is_none_or(|title| !safe_text(title))
        || original.next().is_some()
    {
        return Err(bad("originating page does not match same-entity sitelink"));
    }
    let item = candidate
        .qid
        .as_deref()
        .filter(|q| qid(q))
        .ok_or_else(|| bad("same entity QID required"))?;
    let mut category = candidate
        .sitelinks
        .iter()
        .filter(|s| s.site == IdentitySite::Commons);
    let link = category
        .next()
        .ok_or_else(|| bad("Commons category not observed on selected entity"))?;
    if category.next().is_some() || !category_title(&link.title) {
        return Err(bad("one canonical same-entity Commons category required"));
    }
    Ok((item, &link.title))
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Query {
    CategoryMembers(String),
    ImageInformation(Vec<u64>),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityMediaRequest(Query);
impl IdentityMediaRequest {
    pub fn endpoint(&self) -> &'static str {
        ENDPOINT
    }

    /// Host sends individually URL-encoded parameters, never follows redirects
    /// or continuation. The only file selector is a previously returned ID.
    pub fn params(&self) -> Vec<(&'static str, String)> {
        let mut args = vec![
            ("action", "query".into()),
            ("format", "json".into()),
            ("formatversion", "2".into()),
        ];
        args.extend(match &self.0 {
            Query::CategoryMembers(title) => vec![
                ("list","categorymembers".into()),
                ("cmtitle",title.clone()),
                ("cmtype","file".into()),
                ("cmlimit",MAX_CATEGORY_FILES.to_string()),
                ("cmprop","ids|title".into()),
            ],
            Query::ImageInformation(ids) => vec![
                ("pageids",ids.iter().map(u64::to_string).collect::<Vec<_>>().join("|")),
                ("prop","imageinfo".into()),
                ("iilimit","1".into()),
                ("iiprop","url|size|mime|timestamp|sha1|extmetadata".into()),
                ("iiextmetadatafilter","LicenseShortName|LicenseUrl|Artist|Credit|Restrictions|AttributionRequired|License".into()),
            ],
        });
        args
    }

    fn phase(&self) -> MediaPhase {
        match self.0 {
            Query::CategoryMembers(_) => MediaPhase::CategoryMembers,
            Query::ImageInformation(_) => MediaPhase::ImageInformation,
        }
    }
}
pub trait IdentityMediaTransport {
    /// Pinned Commons HTTPS-only metadata GET. Enforce the shared deadline
    /// and 256 KiB response cap; do not retry, follow redirects or fetch assets.
    fn get(
        &mut self,
        request: &IdentityMediaRequest,
        deadline: Instant,
    ) -> std::result::Result<IdentityResponse, IdentityTransportFailure>;
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaPhase {
    CategoryMembers,
    ImageInformation,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaCallStatus {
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
pub struct MediaCall {
    pub phase: MediaPhase,
    pub requested_file_ids: Vec<u64>,
    pub status: MediaCallStatus,
    pub http_status: Option<u16>,
    pub response_bytes: Option<usize>,
    pub response_sha256: Option<String>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaCandidateState {
    /// Only metadata passed the existing local policy. This does not approve
    /// a download, guarantee copyright, or identify what the file depicts.
    MetadataEligible,
    MetadataNotEligible,
    Missing,
    MetadataUnavailable,
}
#[derive(Debug, Clone, Serialize)]
pub struct IdentityMediaCandidate {
    pub page_id: u64,
    pub title: String,
    pub state: MediaCandidateState,
    pub metadata_requested: bool,
    pub rights_metadata: Option<Value>,
    pub physical_photo_verified: bool,
    pub subject_identity_verified: bool,
    // Private carrier shape; the official receipt discloses neither raw HTML
    // nor an externally reported candidate asset URL to model callers.
    #[serde(skip)]
    admission_lead: Option<Value>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaState {
    CategoryUnavailable,
    NoFilesInResponse,
    FileMetadataUnavailable,
    FileMetadataPartial,
    FileMetadataRead,
}
#[derive(Debug, Clone, Serialize)]
pub struct IdentityMediaReport {
    pub schema: &'static str,
    pub state: MediaState,
    pub qid: String,
    pub category_title: String,
    pub category_has_more: bool,
    pub candidates: Vec<IdentityMediaCandidate>,
    pub calls: Vec<MediaCall>,
    pub transport_attempts: usize,
    pub download_authorized: bool,
    pub actual_asset_downloads: usize,
    pub subject_identity_verified: bool,
    pub execution_authorized: bool,
}
impl IdentityMediaReport {
    /// Only the host's later, separately approved acquisition may use this
    /// existing normal admission request. A metadata receipt is not approval.
    pub fn prepare_acquisition(&self, page_id: u64) -> Result<Value> {
        let lead = self
            .eligible_lead(page_id)
            .ok_or_else(|| bad("eligible file metadata from this category run required"))?;
        commons_image::request_for_verified_metadata(lead)
    }
    /// For a later separately approved download, give the existing Commons
    /// recheck the exact local lead, not a user supplied file ID/URL override.
    pub(crate) fn eligible_lead(&self, page_id: u64) -> Option<&Value> {
        self.candidates
            .iter()
            .find(|row| row.page_id == page_id)
            .and_then(|row| row.admission_lead.as_ref())
    }
}
fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn received<T>(
    carrier: &mut impl IdentityMediaTransport,
    request: IdentityMediaRequest,
    deadline: Instant,
    calls: &mut Vec<MediaCall>,
    parse: impl FnOnce(&Value) -> Option<T>,
) -> Option<T> {
    if Instant::now() >= deadline || calls.len() >= MAX_MEDIA_METADATA_CALLS {
        return None;
    }
    let mut call = MediaCall {
        phase: request.phase(),
        requested_file_ids: match &request.0 {
            Query::CategoryMembers(_) => vec![],
            Query::ImageInformation(ids) => ids.clone(),
        },
        status: MediaCallStatus::Unavailable,
        http_status: None,
        response_bytes: None,
        response_sha256: None,
    };
    let result = match carrier.get(&request, deadline) {
        Err(f) => {
            call.status = match f {
                IdentityTransportFailure::Timeout => MediaCallStatus::Timeout,
                IdentityTransportFailure::TooLarge => MediaCallStatus::TooLarge,
                IdentityTransportFailure::Unavailable => MediaCallStatus::Unavailable,
            };
            None
        }
        Ok(r) => {
            call.http_status = Some(r.http_status);
            call.response_bytes = Some(r.body.len());
            if Instant::now() >= deadline {
                call.status = MediaCallStatus::Timeout;
                None
            } else if r.body.len() > MAX_IDENTITY_RESPONSE_BYTES {
                call.status = MediaCallStatus::TooLarge;
                None
            } else {
                call.response_sha256 = Some(sha(&r.body));
                match r.http_status {
                    429 => {
                        call.status = MediaCallStatus::RateLimited;
                        None
                    }
                    503 => {
                        call.status = MediaCallStatus::ServiceUnavailable;
                        None
                    }
                    200 => {
                        let root = strict_json_bounded(&r.body, MAX_IDENTITY_RESPONSE_BYTES).ok();
                        if root
                            .as_ref()
                            .and_then(|v| v["error"]["code"].as_str())
                            .is_some_and(|s| s == "ratelimited" || s == "maxlag")
                        {
                            call.status = MediaCallStatus::RateLimited;
                            None
                        } else {
                            let usable = root.as_ref().and_then(parse);
                            call.status = if usable.is_some() {
                                MediaCallStatus::Decoded
                            } else {
                                MediaCallStatus::InvalidResponse
                            };
                            usable
                        }
                    }
                    _ => {
                        call.status = MediaCallStatus::HttpRejected;
                        None
                    }
                }
            }
        }
    };
    calls.push(call);
    result
}
fn parse_members(v: &Value) -> Option<(Vec<IdentityMediaCandidate>, bool)> {
    if v.get("error").is_some() {
        return None;
    }
    let rows = v["query"]["categorymembers"].as_array()?;
    if rows.len() > MAX_CATEGORY_FILES {
        return None;
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let page_id = row["pageid"]
            .as_u64()
            .filter(|id| (1..=MAX_PAGE_ID).contains(id))?;
        let title = row["title"].as_str().filter(|title| file_title(title))?;
        if row["ns"] != 6 || !seen.insert(page_id) {
            return None;
        }
        out.push(IdentityMediaCandidate {
            page_id,
            title: title.to_owned(),
            state: MediaCandidateState::MetadataUnavailable,
            metadata_requested: false,
            rights_metadata: None,
            physical_photo_verified: false,
            subject_identity_verified: false,
            admission_lead: None,
        });
    }
    Some((out, v.get("continue").is_some()))
}
fn parse_image_info(
    v: &Value,
    members: &[IdentityMediaCandidate],
) -> Option<Vec<IdentityMediaCandidate>> {
    if v.get("continue").is_some() || v.get("error").is_some() {
        return None;
    }
    let rows = v["query"]["pages"].as_array()?;
    if rows.len() != members.len() {
        return None;
    }
    let expected: BTreeMap<_, _> = members.iter().map(|r| (r.page_id, &r.title)).collect();
    let mut by_id = BTreeMap::new();
    for row in rows {
        let id = row["pageid"].as_u64()?;
        let expected_title = expected.get(&id)?;
        if by_id.contains_key(&id) {
            return None;
        }
        // Report a missing file but do not bind metadata to it or an unknown ID.
        let missing = row["missing"] == true;
        if !missing && (row["ns"] != 6 || row["title"].as_str()? != expected_title.as_str()) {
            return None;
        }
        let mut candidate = IdentityMediaCandidate {
            page_id: id,
            title: (*expected_title).clone(),
            state: MediaCandidateState::Missing,
            metadata_requested: true,
            rights_metadata: None,
            physical_photo_verified: false,
            subject_identity_verified: false,
            admission_lead: None,
        };
        if !missing {
            // Reuse the exact existing, bounded Commons single-file rights
            // policy without changing its former five-file prefix API.
            let single = json!({"batchcomplete":true,"query":{"pages":[row]}});
            let (leads, more) =
                commons_image::parse_leads(&serde_json::to_vec(&single).ok()?).ok()?;
            if leads.len() != 1 || more {
                return None;
            }
            let lead = leads.into_iter().next()?;
            candidate.rights_metadata = lead
                .get("rights_metadata")
                .filter(|r| !r.is_null())
                .cloned();
            if lead["acquisition_eligible"] == true {
                candidate.state = MediaCandidateState::MetadataEligible;
                candidate.admission_lead = Some(lead);
            } else {
                candidate.state = MediaCandidateState::MetadataNotEligible;
            }
        }
        by_id.insert(id, candidate);
    }
    members.iter().map(|r| by_id.remove(&r.page_id)).collect()
}

/// Host must provide the selected candidate from this session's live identity
/// report; serialized caller DTO and an arbitrary URL/file name are not inputs.
pub fn resolve_identity_media(
    candidate: &IdentityCandidate,
    transport: &mut impl IdentityMediaTransport,
) -> Result<IdentityMediaReport> {
    let (qid, cat) = selected_category(candidate)?;
    let deadline = Instant::now() + MEDIA_METADATA_TIMEOUT;
    let mut report = IdentityMediaReport {
        schema: "tomoai.reference-identity-media/1",
        state: MediaState::CategoryUnavailable,
        qid: qid.into(),
        category_title: cat.into(),
        category_has_more: false,
        candidates: vec![],
        calls: vec![],
        transport_attempts: 0,
        download_authorized: false,
        actual_asset_downloads: 0,
        subject_identity_verified: false,
        execution_authorized: false,
    };
    let members = received(
        transport,
        IdentityMediaRequest(Query::CategoryMembers(cat.to_owned())),
        deadline,
        &mut report.calls,
        parse_members,
    );
    if let Some((rows, more)) = members {
        report.category_has_more = more;
        if rows.is_empty() {
            report.state = MediaState::NoFilesInResponse;
        } else {
            report.candidates = rows;
            let mut parsed = 0;
            // Each file is requested at most once. One category listing has
            // already checked uniqueness; batches are non-overlapping slices
            // of its original order. Preserve completed metadata on failure.
            for batch in report.candidates.chunks_mut(MAX_IMAGEINFO_BATCH) {
                let q = Query::ImageInformation(batch.iter().map(|r| r.page_id).collect());
                let calls_before = report.calls.len();
                let inspected = received(
                    transport,
                    IdentityMediaRequest(q),
                    deadline,
                    &mut report.calls,
                    |v| parse_image_info(v, batch),
                );
                if report.calls.len() > calls_before {
                    for row in batch.iter_mut() {
                        row.metadata_requested = true;
                    }
                }
                let Some(rows) = inspected else {
                    break;
                };
                parsed += rows.len();
                for (target, observed) in batch.iter_mut().zip(rows) {
                    *target = observed;
                }
            }
            report.state = if parsed == report.candidates.len() {
                MediaState::FileMetadataRead
            } else if parsed == 0 {
                MediaState::FileMetadataUnavailable
            } else {
                MediaState::FileMetadataPartial
            };
        }
    }
    report.transport_attempts = report.calls.len();
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reference_identity::{IdentitySitelink, PageCandidate, WikiLanguage};
    use std::collections::VecDeque;

    fn candidate(category: &str) -> IdentityCandidate {
        IdentityCandidate {
            page: PageCandidate {
                language: WikiLanguage::En,
                page_id: 212,
            },
            title: Some("Example house".into()),
            qid: Some("Q777".into()),
            kind: IdentityKind::Building,
            reason: IdentityReason::WikidataBuildingClass,
            sitelinks: vec![
                IdentitySitelink {
                    site: IdentitySite::EnWiki,
                    title: "Example house".into(),
                },
                IdentitySitelink {
                    site: IdentitySite::Commons,
                    title: category.into(),
                },
            ],
            registry_claims: vec![],
            registry_conflicts: vec![],
            wikidata_lastrevid: Some(543),
            page_language_aliases: vec![],
            page_aliases_more_not_requested: None,
            identity_verified: false,
        }
    }

    #[derive(Default)]
    struct Scripted {
        requests: Vec<IdentityMediaRequest>,
        replies: VecDeque<IdentityResponse>,
        deadline: Option<Instant>,
    }
    impl Scripted {
        fn reply(mut self, status: u16, value: Value) -> Self {
            self.replies.push_back(IdentityResponse {
                http_status: status,
                body: serde_json::to_vec(&value).unwrap(),
            });
            self
        }
    }
    impl IdentityMediaTransport for Scripted {
        fn get(
            &mut self,
            r: &IdentityMediaRequest,
            deadline: Instant,
        ) -> std::result::Result<IdentityResponse, IdentityTransportFailure> {
            assert_eq!(*self.deadline.get_or_insert(deadline), deadline);
            assert_eq!(r.endpoint(), ENDPOINT);
            self.requests.push(r.clone());
            Ok(self
                .replies
                .pop_front()
                .expect("no extra request, continuation or replay"))
        }
    }
    fn members(ids: &[u64]) -> Value {
        json!({"continue":{"cmcontinue":"next page not requested"},"query":{"categorymembers":
            ids.iter().map(|id|json!({"pageid":id,"ns":6,"title":format!("File:Example_{id}.jpg")})).collect::<Vec<_>>()
        }})
    }
    fn image(id: u64, license: bool) -> Value {
        let rights = if license {
            json!({
                "Restrictions":{"value":""},"LicenseShortName":{"value":"CC BY 4.0"},
                "LicenseUrl":{"value":"https://creativecommons.org/licenses/by/4.0"},
                "License":{"value":"cc-by-4.0"},"Artist":{"value":"Example author"},
                "Credit":{"value":"Example credit"},"AttributionRequired":{"value":"true"},
            })
        } else {
            Value::Null
        };
        json!({"pageid":id,"ns":6,"title":format!("File:Example_{id}.jpg"),"imageinfo":[{
            "url":format!("https://upload.wikimedia.org/wikipedia/commons/a/ab/Example_{id}.jpg"),
            "size":25000,"width":600,"height":800,"mime":"image/jpeg","sha1":"a".repeat(40),"extmetadata":rights,
        }]})
    }
    fn info(images: Vec<Value>) -> Value {
        json!({"batchcomplete":true,"query":{"pages":images}})
    }

    #[test]
    fn same_entity_category_to_eight_exact_file_ids_rights_but_not_identity() {
        let ids = [21, 32, 43, 54, 65, 76, 87, 98];
        let mut t = Scripted::default().reply(200, members(&ids));
        for batch in ids.chunks(MAX_IMAGEINFO_BATCH) {
            t = t.reply(
                200,
                info(batch.iter().rev().map(|id| image(*id, *id == 21)).collect()),
            );
        }
        let r = resolve_identity_media(&candidate("Category:Example House"), &mut t).unwrap();
        assert_eq!(r.state, MediaState::FileMetadataRead);
        assert_eq!(r.transport_attempts, 4);
        assert!(r.category_has_more);
        assert_eq!(
            t.requests[0]
                .params()
                .iter()
                .find(|(k, _)| *k == "cmlimit")
                .unwrap()
                .1,
            "8"
        );
        let queried = t
            .requests
            .iter()
            .skip(1)
            .map(|req| {
                let params = req.params();
                assert!(!params
                    .iter()
                    .any(|(k, _)| *k == "titles" || *k == "cmtitle"));
                params.into_iter().find(|(k, _)| *k == "pageids").unwrap().1
            })
            .collect::<Vec<_>>();
        assert_eq!(queried, ["21|32|43", "54|65|76", "87|98"]);
        assert_eq!(
            r.calls
                .iter()
                .map(|c| c.requested_file_ids.clone())
                .collect::<Vec<_>>(),
            [vec![], vec![21, 32, 43], vec![54, 65, 76], vec![87, 98]]
        );
        assert!(r.candidates.iter().all(|r| r.metadata_requested));
        assert_eq!(
            r.candidates.iter().map(|c| c.page_id).collect::<Vec<_>>(),
            ids
        );
        assert_eq!(r.candidates[0].state, MediaCandidateState::MetadataEligible);
        assert!(r
            .candidates
            .iter()
            .skip(1)
            .all(|r| r.state == MediaCandidateState::MetadataNotEligible));
        assert!(r
            .candidates
            .iter()
            .all(|r| !r.physical_photo_verified && !r.subject_identity_verified));
        assert_eq!(r.actual_asset_downloads, 0);
        assert!(!r.download_authorized && !r.execution_authorized && !r.subject_identity_verified);
        let rj = serde_json::to_string(&r).unwrap();
        assert!(!rj.contains("upload.wikimedia.org"));
        assert_eq!(
            r.prepare_acquisition(21).unwrap()["source_id"],
            "commons-file-21"
        );
        assert!(r.prepare_acquisition(32).is_err() && r.prepare_acquisition(1234).is_err());
        assert!(r.calls.iter().all(|c| c.response_sha256.is_some()));
    }

    #[test]
    fn categories_and_unrelated_ids_or_renamed_files_are_refused() {
        let mut t = Scripted::default();
        for bad in [
            "File:Example.jpg",
            "https://other.invalid/",
            "Category:https://other.invalid",
            "Category:Example?titles=Other",
            "Category: Example ",
            "Category:fake|other",
        ] {
            assert!(resolve_identity_media(&candidate(bad), &mut t).is_err());
        }
        let mut duplicate = candidate("Category:Example House");
        duplicate.sitelinks.push(duplicate.sitelinks[1].clone());
        assert!(resolve_identity_media(&duplicate, &mut t).is_err());
        let mut wrong_title = candidate("Category:Example House");
        wrong_title.title = Some("Another house".into());
        assert!(resolve_identity_media(&wrong_title, &mut t).is_err());
        assert!(t.requests.is_empty());
        let mut renamed = image(21, true);
        renamed["title"] = json!("File:Changed.jpg");
        for images in [
            vec![image(99, true)],
            vec![image(21, true), image(21, true)],
            vec![renamed],
        ] {
            let mut t = Scripted::default()
                .reply(200, members(&[21]))
                .reply(200, info(images));
            let r = resolve_identity_media(&candidate("Category:Example House"), &mut t).unwrap();
            assert_eq!(r.state, MediaState::FileMetadataUnavailable);
            assert!(r.prepare_acquisition(21).is_err());
        }
    }
    #[test]
    fn empty_limit_503_or_missing_are_never_refetched() {
        let c = candidate("Category:Example House");
        for (status, payload, state, witness) in [
            (
                200,
                members(&[]),
                MediaState::NoFilesInResponse,
                MediaCallStatus::Decoded,
            ),
            (
                200,
                members(&[1, 2, 3, 4, 5, 6, 7, 8, 9]),
                MediaState::CategoryUnavailable,
                MediaCallStatus::InvalidResponse,
            ),
            (
                200,
                members(&[1, 1]),
                MediaState::CategoryUnavailable,
                MediaCallStatus::InvalidResponse,
            ),
            (
                503,
                json!({}),
                MediaState::CategoryUnavailable,
                MediaCallStatus::ServiceUnavailable,
            ),
            (
                429,
                json!({}),
                MediaState::CategoryUnavailable,
                MediaCallStatus::RateLimited,
            ),
        ] {
            let mut t = Scripted::default().reply(status, payload);
            let r = resolve_identity_media(&c, &mut t).unwrap();
            assert_eq!(r.state, state);
            assert_eq!(r.calls[0].status, witness);
            assert_eq!(r.transport_attempts, 1);
        }
        let mut t = Scripted::default()
            .reply(200, members(&[21]))
            .reply(200, info(vec![json!({"pageid":21,"missing":true})]));
        let r = resolve_identity_media(&c, &mut t).unwrap();
        assert_eq!(r.candidates[0].state, MediaCandidateState::Missing);
        assert!(r.prepare_acquisition(21).is_err());
        let mut t = Scripted::default()
            .reply(200, members(&[21]))
            .reply(503, json!({}));
        let r = resolve_identity_media(&c, &mut t).unwrap();
        assert_eq!(r.calls[1].status, MediaCallStatus::ServiceUnavailable);
        assert_eq!(r.state, MediaState::FileMetadataUnavailable);
        assert_eq!(r.transport_attempts, 2);
        assert!(r.prepare_acquisition(21).is_err());
    }

    #[test]
    fn failed_middle_batch_keeps_completed_and_skips_remaining_ids() {
        let c = candidate("Category:Example House");
        let ids = [21, 32, 43, 54, 65, 76, 87, 98];
        let mut t = Scripted::default()
            .reply(200, members(&ids))
            .reply(
                200,
                info(vec![image(43, false), image(21, true), image(32, false)]),
            )
            .reply(503, json!({"status":"maintenance"}));
        let r = resolve_identity_media(&c, &mut t).unwrap();
        assert_eq!(r.state, MediaState::FileMetadataPartial);
        assert_eq!(r.transport_attempts, 3);
        assert_eq!(r.calls[2].status, MediaCallStatus::ServiceUnavailable);
        assert_eq!(r.calls[2].requested_file_ids, [54, 65, 76]);
        assert_eq!(r.candidates[0].state, MediaCandidateState::MetadataEligible);
        assert!(r.prepare_acquisition(21).is_ok());
        assert!(r.candidates[3..6]
            .iter()
            .all(|c| c.metadata_requested && c.state == MediaCandidateState::MetadataUnavailable));
        assert!(r.candidates[6..]
            .iter()
            .all(|c| !c.metadata_requested && c.state == MediaCandidateState::MetadataUnavailable));
        assert!(r.prepare_acquisition(54).is_err() && r.prepare_acquisition(87).is_err());
        assert!(!r.download_authorized && r.actual_asset_downloads == 0);

        let mut cross_batch = Scripted::default().reply(200, members(&ids)).reply(
            200,
            info(vec![image(21, true), image(32, false), image(54, true)]),
        );
        let r = resolve_identity_media(&c, &mut cross_batch).unwrap();
        assert_eq!(r.state, MediaState::FileMetadataUnavailable);
        assert_eq!(r.calls[1].status, MediaCallStatus::InvalidResponse);
        assert_eq!(r.transport_attempts, 2);
        assert!(r.prepare_acquisition(54).is_err());
    }

    /// Explicit live control only; reuse the current resolver and pinned
    /// production metadata transport. No candidate/category is injected.
    #[test]
    #[ignore = "live public Commons metadata GETs require operator opt-in"]
    fn public_live_identity_bound_commons_metadata() {
        use crate::reference_identity::resolve_identity;
        use crate::reference_identity_transport::PinnedIdentityTransport;
        use std::path::PathBuf;

        let curl =
            PathBuf::from(std::env::var_os("TOMOAI_PUBLIC_IDENTITY_CURL").expect("operator curl"));
        let sha = std::env::var("TOMOAI_PUBLIC_IDENTITY_CURL_SHA256").expect("operator pin");
        let mut carrier = PinnedIdentityTransport::new(&curl, &sha).expect("pinned public carrier");
        // Independently observed public search page ID, not a project rule.
        let upstream = resolve_identity(
            &[PageCandidate {
                language: WikiLanguage::Zh,
                page_id: 1048014,
            }],
            &mut carrier,
        )
        .unwrap();
        println!("identity={}", serde_json::to_string(&upstream).unwrap());
        let c = &upstream.candidates[0];
        assert_eq!(
            c.kind,
            IdentityKind::Building,
            "identity unavailable; no Commons call"
        );
        assert_eq!(c.qid.as_deref(), Some("Q914231"));
        let media = resolve_identity_media(c, &mut carrier).unwrap();
        println!("metadata={}", serde_json::to_string(&media).unwrap());
        assert_eq!(media.category_title, "Category:Rietveld Schröder House");
        assert_eq!(media.state, MediaState::FileMetadataRead);
        assert_eq!(
            media.transport_attempts,
            1 + media.candidates.len().div_ceil(MAX_IMAGEINFO_BATCH)
        );
        assert!(media
            .calls
            .iter()
            .all(|c| c.requested_file_ids.len() <= MAX_IMAGEINFO_BATCH));
        assert!(media.calls.iter().all(|c| c.http_status == Some(200)));
        assert!(!media.candidates.is_empty() && media.candidates.len() <= MAX_CATEGORY_FILES);
        assert!(!media
            .candidates
            .iter()
            .any(|c| c.physical_photo_verified || c.subject_identity_verified));
        assert_eq!(media.actual_asset_downloads, 0);
        assert!(
            !media.download_authorized
                && !media.subject_identity_verified
                && !media.execution_authorized
        );
    }
}
