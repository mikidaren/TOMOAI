//! Scoped public-reference research for one original user goal.
//! URLs/receipts are process-local, not model-provided capabilities.
use crate::{
    public_source_acquisition::{prepare_source_acquisition, run_source_acquisition},
    reference_public_discovery::{
        openverse_image, prepare_public_discovery, prepare_public_source_links,
        run_public_discovery, run_public_source_links,
    },
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};
pub const TOOL: &str = "tomoai_public_research";
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn denied(s: &str) -> Fault {
    Fault::new(ErrorCode::WriteNotAuthorized, s)
}
#[derive(Clone, Copy)]
pub enum Phase {
    Search,
    Identity,
    OfficialIdentity,
    AuthorityCatalog,
    CatalogOfficialRecord,
    IdentityMedia,
    IdentitySummary,
    Links,
    Acquire,
    CommonsImages,
    AcquireCommonsImage,
    OpenverseImages,
    AcquireOpenverseImage,
    BrowserImages,
    OpenBrowserImage,
}
pub trait ResearchAuthority {
    fn permit(&mut self, phase: Phase, prepared: &Value) -> bool;
    fn bind_source(&mut self, exact_url: &str, source_id: &str) -> Option<Value>;
}
#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Search,
    DiscoverAuthority {
        provider: crate::reference_authority_catalog::Provider,
    },
    FetchCatalogRecord {
        lead_id: u16,
    },
    SourceLinks {
        page_id: u64,
    },
    VerifyRegistry {
        page_id: u64,
    },
    IdentityMedia {
        page_id: u64,
    },
    DescribeBuilding {
        page_id: u64,
    },
    Acquire {
        lead_id: u16,
    },
    SourceAttachments {
        lead_id: u16,
    },
    DerivePdf {
        lead_id: u16,
    },
    InspectImage {
        lead_id: u16,
    },
    CommonsImages,
    CommonsImagesForAlias {
        page_id: u64,
        language: crate::reference_identity::WikiLanguage,
    },
    AcquireCommonsImage {
        page_id: u64,
    },
    OpenverseImages,
    OpenverseImagesForCandidate {
        page_id: u64,
    },
    OpenverseImagesForAlias {
        page_id: u64,
        language: crate::reference_identity::WikiLanguage,
    },
    AcquireOpenverseImage {
        lead_id: u16,
    },
    BrowserImages,
    BrowserImagesForAlias {
        page_id: u64,
        language: crate::reference_identity::WikiLanguage,
    },
    BrowserOpenImage {
        lead_id: u16,
    },
}
pub fn schema() -> Value {
    json!({"oneOf":[{"type":"object","properties":{"operation":{"const":"search"}},"required":["operation"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"discover_authority"},"provider":{"enum":["unesco","crossref"]}},"required":["operation","provider"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"fetch_catalog_record"},"lead_id":{"type":"integer","minimum":1,"maximum":5}},"required":["operation","lead_id"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"source_links"},"page_id":{"type":"integer","minimum":1,"maximum":9007199254740991u64}},"required":["operation","page_id"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"describe_building"},"page_id":{"type":"integer","minimum":1,"maximum":9007199254740991u64}},"required":["operation","page_id"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"identity_media"},"page_id":{"type":"integer","minimum":1,"maximum":9007199254740991u64}},"required":["operation","page_id"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"verify_registry"},"page_id":{"type":"integer","minimum":1,"maximum":9007199254740991u64}},"required":["operation","page_id"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"acquire"},"lead_id":{"type":"integer","minimum":1,"maximum":64}}, "required":["operation","lead_id"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"source_attachments"},"lead_id":{"type":"integer","minimum":1,"maximum":64}},"required":["operation","lead_id"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"derive_pdf"},"lead_id":{"type":"integer","minimum":1,"maximum":64}},"required":["operation","lead_id"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"inspect_image"},"lead_id":{"type":"integer","minimum":1,"maximum":64}},"required":["operation","lead_id"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"commons_images"}},"required":["operation"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"commons_images_for_alias"},"page_id":{"type":"integer","minimum":1,"maximum":9007199254740991u64},"language":{"enum":["zh","en","fr","nl","de","es"]}},"required":["operation","page_id","language"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"acquire_commons_image"},"page_id":{"type":"integer","minimum":1,"maximum":9007199254740991u64}},"required":["operation","page_id"],"additionalProperties":false} ,{"type":"object","properties":{"operation":{"const":"openverse_images"}},"required":["operation"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"openverse_images_for_candidate"},"page_id":{"type":"integer","minimum":1,"maximum":9007199254740991u64}},"required":["operation","page_id"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"acquire_openverse_image"},"lead_id":{"type":"integer","minimum":1,"maximum":5}},"required":["operation","lead_id"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"openverse_images_for_alias"},"page_id":{"type":"integer","minimum":1,"maximum":9007199254740991u64},"language":{"enum":["zh","en","fr","nl","de","es"]}},"required":["operation","page_id","language"],"additionalProperties":false}]})
}
/// Browser carrier is a trusted host capability, never constructed from MCP data.
#[derive(Clone)]
pub(crate) struct BrowserImageLead {
    pub(crate) title: String,
    pub(crate) page_url: String,
    pub(crate) preview_url: String,
    pub(crate) displayed_domain: Option<String>,
}
pub(crate) struct BrowserSearchResult {
    pub(crate) observed_http_status: Option<u16>,
    pub(crate) fresh_unauthenticated_browser: bool,
    pub(crate) blocked_or_challenge: bool,
    pub(crate) leads: Vec<BrowserImageLead>,
}
pub(crate) struct BrowserOpenedImage {
    pub(crate) page_source: crate::source_receipt::SourceReceipt,
    pub(crate) observed_page_url: String,
    pub(crate) navigation_http_status: u16,
    pub(crate) ordinary_public_page_visible: bool,
    pub(crate) fresh_unauthenticated_browser: bool,
    pub(crate) blocked_or_challenge: bool,
    pub(crate) screenshot_bytes: Vec<u8>,
}
pub(crate) trait BrowserResearchCarrier {
    fn search(&mut self, query: &str, deadline: Instant) -> Result<BrowserSearchResult>;
    fn open(&mut self, lead: &BrowserImageLead, deadline: Instant) -> Result<BrowserOpenedImage>;
    fn provider_blocked(&self) -> bool {
        false
    }
}
pub(crate) struct AcquiredBrowserReferenceAsset {
    pub(crate) goal_sha256: String,
    pub(crate) page_source: crate::source_receipt::SourceReceipt,
    pub(crate) observed_page_url: String,
    pub(crate) publisher_page_url: String,
    pub(crate) navigation_http_status: u16,
    pub(crate) ordinary_public_page_visible: bool,
    pub(crate) fresh_unauthenticated_browser: bool,
    pub(crate) blocked_or_challenge: bool,
    pub(crate) screenshot_bytes: Vec<u8>,
    pub(crate) encoded_sha256: String,
    pub(crate) rgb_sha256: String,
}
pub(crate) fn schema_for_browser(enabled: bool) -> Value {
    let mut s = schema();
    if enabled {
        let rows = s["oneOf"].as_array_mut().expect("public research schema");
        rows.extend([
            json!({"type":"object","properties":{"operation":{"const":"browser_images"}},"required":["operation"],"additionalProperties":false}),
            json!({"type":"object","properties":{"operation":{"const":"browser_images_for_alias"},"page_id":{"type":"integer","minimum":1,"maximum":9007199254740991u64},"language":{"enum":["zh","en","fr","nl","de","es"]}},"required":["operation","page_id","language"],"additionalProperties":false}),
            json!({"type":"object","properties":{"operation":{"const":"browser_open_image"},"lead_id":{"type":"integer","minimum":1,"maximum":8}},"required":["operation","lead_id"],"additionalProperties":false}),
        ]);
    }
    s
}
#[derive(Debug)]
struct CatalogLedger {
    goal_sha: String,
    disclosure_sha: String,
    response_sha: String,
    rows: BTreeMap<u16, String>,
}
impl CatalogLedger {
    fn admit(
        goal_sha: &str,
        disclosure_sha: &str,
        r: &crate::reference_authority_catalog::CatalogReport,
    ) -> Option<Self> {
        use crate::reference_authority_catalog::{CatalogId, CatalogState, Provider};
        if r.provider != Provider::Unesco || r.state != CatalogState::Leads || r.http_status != 200
        {
            return None;
        }
        let mut rows = BTreeMap::new();
        for (i, c) in r.candidates.iter().enumerate() {
            let CatalogId::UnescoProperty { property } = &c.id else {
                return None;
            };
            crate::reference_subject_scope::unesco_record_url(property).ok()?;
            rows.insert(u16::try_from(i + 1).ok()?, property.clone());
        }
        if rows.is_empty() {
            return None;
        }
        Some(Self {
            goal_sha: goal_sha.into(),
            disclosure_sha: disclosure_sha.into(),
            response_sha: r.response_sha256.clone()?,
            rows,
        })
    }
    fn property(&self, goal: &str, lead: u16) -> Result<&str> {
        if self.goal_sha != goal {
            return Err(bad("stale catalog goal"));
        }
        self.rows
            .get(&lead)
            .map(String::as_str)
            .ok_or_else(|| bad("unknown current catalog lead"))
    }
    fn leads(&self) -> Vec<Value> {
        self.rows
            .iter()
            .map(|(id, p)| json!({"lead_id":id,"property":p,"candidate_only":true}))
            .collect()
    }
}
#[derive(Clone)]
struct OfficialRaw {
    receipt: crate::source_receipt::SourceReceipt,
    raw: Vec<u8>,
    fetched_disclosure_sha: String,
}
#[derive(Clone)]
enum RegistryMemo {
    Consumed {
        state: &'static str,
        http_status: Option<u16>,
        observed_bytes: Option<usize>,
        response_sha: Option<String>,
    },
    Ready(OfficialRaw),
}
#[derive(Default)]
struct RegistryCache {
    by_url: BTreeMap<String, RegistryMemo>,
}
impl RegistryCache {
    fn get_or_fetch(
        &mut self,
        url: String,
        fetch: impl FnOnce() -> Result<RegistryMemo>,
    ) -> Result<(RegistryMemo, bool)> {
        if let Some(m) = self.by_url.get(&url) {
            return Ok((m.clone(), true));
        }
        if self.by_url.len() >= 2 {
            return Err(bad("official registry canonical request budget"));
        }
        self.by_url.insert(
            url.clone(),
            RegistryMemo::Consumed {
                state: "registry_attempted",
                http_status: None,
                observed_bytes: None,
                response_sha: None,
            },
        );
        let m = fetch()?;
        self.by_url.insert(url, m.clone());
        Ok((m, false))
    }
}

/// One actual decoded public image in the current research session. It is not
/// serializable and carries no permission to transmit or infer identity.
pub(crate) struct AcquiredReferenceAsset {
    pub(crate) goal_sha256: String,
    pub(crate) source: crate::source_receipt::SourceReceipt,
    pub(crate) encoded_bytes: Vec<u8>,
    pub(crate) rgb_sha256: String,
}

pub struct Session {
    base: Vec<u8>,
    original_sha: String,
    armed: bool,
    original_public_photo_requested: bool,
    curl: PathBuf,
    curl_sha: String,
    root: PathBuf,
    authority: Box<dyn ResearchAuthority>,
    search_attempted: bool,
    catalog_attempted: BTreeSet<crate::reference_authority_catalog::Provider>,
    catalog_ledger: Option<CatalogLedger>,
    catalog_registry_attempted: bool,
    registry_cache: RegistryCache,
    links_attempted: bool,
    acquire_attempted: BTreeSet<u16>,
    attempted_source_urls: BTreeSet<String>,
    acquired_sources: BTreeMap<u16, AcquiredResearchSource>,
    attachment_attempted: BTreeSet<u16>,
    pdf_attempted: BTreeSet<u16>,
    image_inspected: BTreeSet<u16>,
    pdf_text_tool: Option<(PathBuf, String)>,
    search_report: Option<Value>,
    identity_report: Option<crate::reference_identity::IdentityReport>,
    registry_attempted: bool,
    category_attempted: bool,
    summary_attempted: bool,
    subject_scope: Option<crate::reference_subject_scope::SubjectScope>,
    links: BTreeMap<u16, Value>,
    commons_attempted: bool,
    commons_alias_attempted: bool,
    commons_success_without_eligible: bool,
    commons_acquire_attempted: BTreeSet<u64>,
    commons_asset_provider_blocked: bool,
    commons_rows: BTreeMap<u64, Value>,
    commons_sha: Option<String>,
    openverse_attempted: bool,
    openverse_acquire_attempted: BTreeSet<u16>,
    openverse_asset_provider_blocked: bool,
    openverse_rows: BTreeMap<u16, Value>,
    openverse_report_sha: Option<String>,
    local_candidate_image: Option<AcquiredReferenceAsset>,
    image_attempted_urls: BTreeSet<String>,
    image_blocked_hosts: BTreeSet<String>,
    image_encoded_sha256: BTreeSet<String>,
    image_rgb_sha256: BTreeSet<String>,
    secondary_text_projection: bool,
    browser: Option<Box<dyn BrowserResearchCarrier>>,
    browser_searched: bool,
    browser_open_attempted: BTreeSet<u16>,
    browser_attempted_urls: BTreeSet<String>,
    browser_provider_blocked: bool,
    browser_captured_count: usize,
    browser_leads: BTreeMap<u16, BrowserImageLead>,
    browser_candidate: Option<AcquiredBrowserReferenceAsset>,
    envelope_facts: Option<crate::agent_numeric_binding::EnvelopeFacts>,
    numeric_source_projections: BTreeMap<u16, Value>,
}
fn as_bytes(v: &Value) -> Vec<u8> {
    serde_json::to_vec(v).expect("Value serializes")
}
fn ensure_time(deadline: Instant, seconds: u64) -> Result<()> {
    if deadline.saturating_duration_since(Instant::now()) < Duration::from_secs(seconds + 1) {
        return Err(Fault::new(
            ErrorCode::LimitExceeded,
            "remaining deadline too short for public carrier",
        ));
    }
    Ok(())
}
impl Session {
    pub fn bind(
        original: &str,
        curl: PathBuf,
        curl_sha: String,
        operator_root: PathBuf,
        authority: Box<dyn ResearchAuthority>,
    ) -> Result<Self> {
        if !curl.is_absolute()
            || !operator_root.is_absolute()
            || curl_sha.len() != 64
            || !curl_sha
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(bad("trusted pinned public carrier or root invalid"));
        }
        let root =
            fs::canonicalize(operator_root).map_err(|_| bad("operator research root absent"))?;
        if !root.is_dir() {
            return Err(bad("operator research root not directory"));
        }
        let base = as_bytes(
            &json!({"schema":"tomoai.reference-public-discovery/1","prompt":original,"allow_named_public_fallback":true}),
        );
        prepare_public_discovery(&base)?;
        Ok(Self {
            base,
            original_sha: crate::agent_loop::hash(original.as_bytes()),
            armed: false,
            original_public_photo_requested:
                crate::reference_public_discovery::public_media_reference_subject(original)
                    .is_some()
                    || original.to_ascii_lowercase().contains("photo")
                    || original.contains("照片")
                    || original.contains("实景")
                    || original.contains("参考图"),
            curl,
            curl_sha,
            root,
            authority,
            search_attempted: false,
            catalog_attempted: BTreeSet::new(),
            catalog_ledger: None,
            catalog_registry_attempted: false,
            registry_cache: RegistryCache::default(),
            links_attempted: false,
            acquire_attempted: BTreeSet::new(),
            attempted_source_urls: BTreeSet::new(),
            acquired_sources: BTreeMap::new(),
            attachment_attempted: BTreeSet::new(),
            pdf_attempted: BTreeSet::new(),
            image_inspected: BTreeSet::new(),
            pdf_text_tool: None,
            search_report: None,
            identity_report: None,
            registry_attempted: false,
            category_attempted: false,
            summary_attempted: false,
            subject_scope: None,
            links: BTreeMap::new(),
            commons_attempted: false,
            commons_alias_attempted: false,
            commons_success_without_eligible: false,
            commons_acquire_attempted: BTreeSet::new(),
            commons_asset_provider_blocked: false,
            commons_rows: BTreeMap::new(),
            commons_sha: None,
            openverse_attempted: false,
            openverse_acquire_attempted: BTreeSet::new(),
            openverse_asset_provider_blocked: false,
            openverse_rows: BTreeMap::new(),
            openverse_report_sha: None,
            local_candidate_image: None,
            image_attempted_urls: BTreeSet::new(),
            image_blocked_hosts: BTreeSet::new(),
            image_encoded_sha256: BTreeSet::new(),
            image_rgb_sha256: BTreeSet::new(),
            secondary_text_projection: false,
            browser: None,
            browser_searched: false,
            browser_open_attempted: BTreeSet::new(),
            browser_attempted_urls: BTreeSet::new(),
            browser_provider_blocked: false,
            browser_captured_count: 0,
            browser_leads: BTreeMap::new(),
            browser_candidate: None,
            envelope_facts: None,
            numeric_source_projections: BTreeMap::new(),
        })
    }
    pub(crate) fn arm(&mut self, prompt: &str) -> Result<()> {
        if self.armed || crate::agent_loop::hash(prompt.as_bytes()) != self.original_sha {
            return Err(denied("public scope is bound to one exact original prompt"));
        }
        self.armed = true;
        Ok(())
    }
    /// Decode only authorizes local review; no exact attachment egress grant is implemented.
    pub(crate) fn admitted_image(&self) -> Result<Option<(Vec<u8>, Value)>> {
        Ok(None)
    }
    /// Trusted host-only one-use handoff. Acquiring an image does not authorize
    /// the caller to send it to any service. The legacy egress path stays closed.
    pub(crate) fn take_local_candidate_image(&mut self) -> Option<AcquiredReferenceAsset> {
        self.local_candidate_image.take()
    }
    /// The trusted provider host may call this only when the user has explicitly
    /// authorized public text egress for the current research. No model input.
    pub(crate) fn bind_browser_research(
        &mut self,
        carrier: Box<dyn BrowserResearchCarrier>,
    ) -> Result<()> {
        if self.armed || self.browser.is_some() {
            return Err(bad(
                "browser research capability must be configured before the goal is armed",
            ));
        }
        self.browser = Some(carrier);
        Ok(())
    }
    pub(crate) fn browser_research_enabled(&self) -> bool {
        self.browser.is_some()
    }
    pub(crate) fn take_browser_candidate_image(&mut self) -> Option<AcquiredBrowserReferenceAsset> {
        self.browser_candidate.take()
    }
    pub(crate) fn enable_secondary_text_projection(&mut self) {
        self.secondary_text_projection = true;
    }
    /// A successful acquired ordinary public article, not a screenshot or an
    /// egress grant. The browser owner must independently observe the same URI.
    pub(crate) fn local_secondary_page_receipt(
        &self,
        lead_id: u16,
    ) -> Result<crate::source_receipt::SourceReceipt> {
        let lead = self
            .links
            .get(&lead_id)
            .ok_or_else(|| bad("unknown selected page lead"))?;
        if !self.armed || lead["secondary_concept_source"] != true {
            return Err(bad("selected secondary article required"));
        }
        let (source, _) = self.retained_source(lead_id)?;
        if source.media != "text/html"
            || !matches!(&source.receipt.source,crate::source_receipt::SourceLocation::PublicHttps{url} if Some(url.as_str())==lead["url"].as_str())
        {
            return Err(bad("retained secondary HTML source differs"));
        }
        Ok(source.receipt)
    }
    pub(crate) fn has_numeric_envelope(&self) -> bool {
        self.envelope_facts.is_some()
    }
    pub(crate) fn bind_numeric(
        &self,
        b: Option<&crate::agent_numeric_binding::EnvelopeBinding>,
        args: &Value,
    ) -> Result<Option<Value>> {
        match (&self.envelope_facts, b) {
            (Some(f), Some(b)) => Ok(Some(f.bind_layout(b, args)?)),
            (Some(_), None) => Err(bad(
                "reported envelope facts available: use their exact role handles and actual component extents",
            )),
            (None, Some(_)) => Err(bad("no same-run acquired nominal envelope")),
            (None, None) => Ok(None),
        }
    }
    fn grant(&mut self, phase: Phase, prep: &Value) -> Result<String> {
        let sha = prep["disclosure_sha256"]
            .as_str()
            .ok_or_else(|| bad("prepared disclosure digest absent"))?;
        if !self.authority.permit(phase, prep) {
            return Err(denied("exact public disclosure not authorized"));
        }
        Ok(sha.to_owned())
    }

    /// Shared canonical official-record acquisition. A new action name cannot
    /// retry an already attempted endpoint, nor re-label its fetch provenance.
    fn registry_artifact(
        &mut self,
        property: &str,
        approved: &str,
        catalog_route: bool,
        deadline: Instant,
    ) -> Result<(RegistryMemo, bool)> {
        use crate::reference_identity::IdentityTransportFailure as F;
        use crate::source_receipt::{
            AcquisitionReceipt, Retention, RightsStatement, SourceLocation, SourceReceipt,
        };
        use std::io::Write;
        let url = crate::reference_subject_scope::unesco_record_url(property)?;
        let curl = &self.curl;
        let pin = &self.curl_sha;
        let root = &self.root;
        self.registry_cache.get_or_fetch(url.clone(), || {
            let mut carrier =
                crate::reference_identity_transport::PinnedIdentityTransport::new(curl, pin)
                    .map_err(|_| bad("official registry carrier unavailable; request consumed"))?;
            let response = carrier.unesco_record(
                property,
                deadline.min(Instant::now() + Duration::from_secs(15)),
            );
            let memo = match response {
                Err(e) => RegistryMemo::Consumed {
                    state: match e {
                        F::Timeout => "timeout",
                        F::TooLarge => "too_large",
                        F::Unavailable => "transport_unavailable",
                    },
                    http_status: None,
                    observed_bytes: None,
                    response_sha: None,
                },
                Ok(r) if r.http_status != 200 => RegistryMemo::Consumed {
                    state: match r.http_status {
                        429 => "rate_limited",
                        503 => "service_unavailable",
                        _ => "registry_http_rejected",
                    },
                    http_status: Some(r.http_status),
                    observed_bytes: Some(r.body.len()),
                    response_sha: Some(crate::agent_loop::hash(&r.body)),
                },
                Ok(r) => {
                    let raw = r.body;
                    let source_id = if catalog_route {
                        format!("official-unesco-registry-{property}")
                    } else {
                        "official-unesco-registry".into()
                    };
                    let receipt = SourceReceipt {
                        schema: "tomoai.source-receipt/1".into(),
                        source_id: source_id.clone(),
                        publisher: "UNESCO".into(),
                        title: "Official registry response".into(),
                        source: SourceLocation::PublicHttps { url: url.clone() },
                        acquisition: AcquisitionReceipt::Bytes {
                            acquired_utc: crate::public_source_acquisition::utc_date(
                                std::time::SystemTime::now(),
                            )?,
                            media_type: "application/json".into(),
                            bytes: raw.len() as u64,
                            sha256: crate::agent_loop::hash(&raw),
                            retention: Retention::AvailableForLocalRecheck,
                        },
                        rights: RightsStatement::Unknown,
                        claims: vec![],
                    };
                    if crate::reference_subject_scope::parse_unesco_record(property, &receipt, &raw)
                        .is_err()
                    {
                        RegistryMemo::Consumed {
                            state: "registry_record_invalid",
                            http_status: Some(200),
                            observed_bytes: Some(raw.len()),
                            response_sha: Some(crate::agent_loop::hash(&raw)),
                        }
                    } else {
                        let stem = if catalog_route {
                            source_id.as_str()
                        } else {
                            "official-registry"
                        };
                        let path = root.join(format!("{stem}.json"));
                        fs::OpenOptions::new()
                            .write(true)
                            .create_new(true)
                            .open(path)
                            .and_then(|mut f| {
                                f.write_all(&raw)?;
                                f.sync_all()
                            })
                            .map_err(|_| bad("fresh registry artifact required"))?;
                        let receipt_path = root.join(format!("{stem}-receipt.json"));
                        fs::OpenOptions::new()
                            .write(true)
                            .create_new(true)
                            .open(receipt_path)
                            .and_then(|mut f| {
                                f.write_all(&as_bytes(
                                    &serde_json::to_value(&receipt).expect("receipt serializes"),
                                ))?;
                                f.sync_all()
                            })
                            .map_err(|_| bad("fresh registry receipt required"))?;
                        RegistryMemo::Ready(OfficialRaw {
                            receipt,
                            raw,
                            fetched_disclosure_sha: approved.into(),
                        })
                    }
                }
            };
            Ok(memo)
        })
    }
    fn selected_image_query(
        &self,
        page_id: Option<u64>,
        alias: Option<crate::reference_identity::WikiLanguage>,
    ) -> Result<Option<(u64, String, Option<crate::reference_identity::WikiLanguage>)>> {
        Ok(if let Some(id) = page_id {
            if self.identity_report.as_ref().is_some_and(|r| {
                r.candidates.iter().any(|c| {
                    c.page.page_id == id
                        && matches!(
                            c.kind,
                            crate::reference_identity::IdentityKind::Place
                                | crate::reference_identity::IdentityKind::Disambiguation
                        )
                })
            }) {
                return Err(bad(
                    "known place/disambiguation is not a building candidate",
                ));
            }
            let title = self
                .search_report
                .as_ref()
                .and_then(|r| r["candidates"].as_array())
                .and_then(|rows| rows.iter().find(|r| r["page_id"] == id))
                .and_then(|r| r["title"].as_str())
                .ok_or_else(|| bad("choose actual same-run candidate page_id for image search"))?
                .to_owned();
            let title = if let Some(lang) = alias {
                self.identity_report.as_ref().and_then(|r|r.candidates.iter().find(|c|c.page.page_id==id && c.title.as_deref()==Some(title.as_str())))
                    .and_then(|c|c.page_language_aliases.iter().find(|l|l.language==lang))
                    .map(|l|l.title.clone()).ok_or_else(||bad("Alias is not an actual returned page_id/language pair. Use an available original-subject image search (browser_images, openverse_images or commons_images) without IDs."))?
            } else {
                title
            };
            Some((id, title, alias))
        } else {
            None
        })
    }
    fn openverse_search(
        &mut self,
        page_id: Option<u64>,
        alias: Option<crate::reference_identity::WikiLanguage>,
        deadline: Instant,
    ) -> Result<Value> {
        if self.openverse_attempted {
            return Err(bad("Openverse query already consumed; no replay"));
        }
        let candidate = self.selected_image_query(page_id, alias)?;
        let selected = candidate
            .as_ref()
            .map(|(id, title, lang)| (*id, title.as_str(), *lang));
        let prep = openverse_image::prepare_search(&self.base, selected)?;
        ensure_time(deadline, 15)?;
        let approved = self.grant(Phase::OpenverseImages, &prep)?;
        ensure_time(deadline, 15)?;
        self.openverse_attempted = true;
        let (mut r, raw) = openverse_image::run_search(
            &self.base,
            &self.curl,
            &self.curl_sha,
            &approved,
            selected,
        )?;
        if let Some(raw) = raw {
            use std::io::Write;
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(self.root.join("openverse-search-response.json"))
                .map_err(|_| bad("new Openverse raw metadata receipt required"))?;
            f.write_all(&raw)
                .map_err(|_| bad("Openverse raw metadata receipt write failed"))?;
            r["raw_metadata_file"] = json!("openverse-search-response.json");
            r["raw_metadata_provider_egress_authorized"] = json!(false);
        }
        let bytes = as_bytes(&json!({"prepared_disclosure":prep,"receipt":r}));
        // Preserve actual observed candidate metadata and query locally before use.
        use std::io::Write;
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.root.join("openverse-search-receipt.json"))
            .map_err(|_| bad("new Openverse search receipt required"))?;
        f.write_all(&bytes)
            .map_err(|_| bad("Openverse search receipt write failed"))?;
        self.openverse_report_sha = Some(crate::agent_loop::hash(&bytes));
        if r["state"] == "image_candidates"
            && r["verified_http_successes"] == 1
            && r["disclosure_sha256"] == approved
        {
            for lead in r["leads"].as_array().into_iter().flatten() {
                if let Some(id) = lead["lead_id"].as_u64().and_then(|n| u16::try_from(n).ok()) {
                    self.openverse_rows.insert(id, lead.clone());
                }
            }
        }
        Ok(
            json!({"schema":"tomoai.public-research-tool-receipt/1","operation":if alias.is_some(){"openverse_images_for_alias"}else if page_id.is_some(){"openverse_images_for_candidate"}else{"openverse_images"},
            "receipt":r,"execution_authorized":false,"metadata_untrusted":true,"provider_egress_authorized":false}),
        )
    }
    fn commons_search(
        &mut self,
        alias: Option<(u64, crate::reference_identity::WikiLanguage)>,
        deadline: Instant,
    ) -> Result<Value> {
        if self.commons_asset_provider_blocked
            || !self.commons_acquire_attempted.is_empty()
            || (alias.is_none() && self.commons_attempted)
            || (alias.is_some()
                && (self.commons_alias_attempted
                    || (self.commons_attempted && !self.commons_success_without_eligible)))
        {
            return Err(bad("Commons search consumed; alias only after successful distinct no-eligible result, never after failed request"));
        }
        let candidate = match alias {
            Some((id, lang)) => self.selected_image_query(Some(id), Some(lang))?,
            None => None,
        };
        let selected = candidate
            .as_ref()
            .and_then(|(id, title, lang)| lang.map(|lang| (*id, title.as_str(), lang)));
        let prep =
            crate::reference_public_discovery::prepare_commons_images_bound(&self.base, selected)?;
        ensure_time(deadline, 15)?;
        let approved = self.grant(Phase::CommonsImages, &prep)?;
        ensure_time(deadline, 15)?;
        self.commons_attempted = true;
        if alias.is_some() {
            self.commons_alias_attempted = true;
        }
        self.commons_success_without_eligible = false;
        let (mut r, raw) = crate::reference_public_discovery::run_commons_images_bound(
            &self.base,
            &self.curl,
            &self.curl_sha,
            &approved,
            selected,
        )?;
        self.commons_asset_provider_blocked = matches!(r["http_status"].as_u64(), Some(403 | 429));
        if let Some(raw) = raw {
            use std::io::Write;
            let name = if alias.is_some() {
                "commons-alias-response.json"
            } else {
                "commons-search-response.json"
            };
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(self.root.join(name))
                .map_err(|_| bad("new bounded Commons metadata response required"))?;
            f.write_all(&raw)
                .and_then(|_| f.sync_all())
                .map_err(|_| bad("Commons metadata receipt write failed"))?;
            r["raw_metadata_file"] = json!(name);
            r["raw_metadata_provider_egress_authorized"] = json!(false);
        }
        if r["disclosure_sha256"] == approved
            && r["verified_http_successes"] == 1
            && matches!(
                r["state"].as_str(),
                Some("image_candidates" | "no_candidates")
            )
        {
            self.commons_rows.clear();
            self.commons_sha = r["response_sha256"].as_str().map(str::to_owned);
            for v in r["leads"].as_array().into_iter().flatten() {
                if let Some(id) = v["page_id"].as_u64() {
                    self.commons_rows.insert(id, v.clone());
                }
            }
            self.commons_success_without_eligible = !self
                .commons_rows
                .values()
                .any(|v| v["acquisition_eligible"] == true);
        }
        Ok(
            json!({"schema":"tomoai.public-research-tool-receipt/1","operation":if alias.is_some(){"commons_images_for_alias"}else{"commons_images"},"receipt":r,"execution_authorized":false,"metadata_untrusted":true}),
        )
    }
    fn save_research_artifact(&self, name: &str, bytes: &[u8]) -> Result<()> {
        use std::io::Write;
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.root.join(name))
            .map_err(|_| bad("new research review artifact required"))?;
        f.write_all(bytes)
            .and_then(|_| f.sync_all())
            .map_err(|_| bad("research review artifact save failed"))
    }
    fn remaining_unique_image_slots(&self) -> usize {
        3usize.saturating_sub(self.image_rgb_sha256.len())
    }
    fn remember_distinct_image(&mut self, encoded: &str, rgb: &str) -> bool {
        if self.remaining_unique_image_slots() == 0
            || self.image_encoded_sha256.contains(encoded)
            || self.image_rgb_sha256.contains(rgb)
        {
            return false;
        }
        self.image_encoded_sha256.insert(encoded.to_owned());
        self.image_rgb_sha256.insert(rgb.to_owned());
        true
    }
    fn public_image_source_host(url: &str) -> &str {
        let host = url
            .strip_prefix("https://")
            .and_then(|r| r.split('/').next())
            .unwrap_or("");
        if host == "thumb.wikimedia.org" {
            "upload.wikimedia.org"
        } else {
            host
        }
    }
    fn remaining_commons_image_ids(&self) -> Vec<u64> {
        if self.commons_asset_provider_blocked
            || self.commons_acquire_attempted.len() >= 3
            || self.remaining_unique_image_slots() == 0
        {
            return vec![];
        }
        self.commons_rows
            .iter()
            .filter_map(|(&id, row)| {
                let url = row["asset_url"].as_str()?;
                (!self.commons_acquire_attempted.contains(&id)
                    && row["acquisition_eligible"] == true
                    && !self
                        .image_blocked_hosts
                        .contains(Self::public_image_source_host(url))
                    && !self.image_attempted_urls.contains(&source_url_key(url))
                    && !self.attempted_source_urls.contains(&source_url_key(url)))
                .then_some(id)
            })
            .collect()
    }
    fn remaining_openverse_image_ids(&self) -> Vec<u16> {
        if self.openverse_asset_provider_blocked
            || self.openverse_acquire_attempted.len() >= 3
            || self.remaining_unique_image_slots() == 0
        {
            return vec![];
        }
        self.openverse_rows
            .iter()
            .filter_map(|(&id, row)| {
                let url = row["asset_url"].as_str()?;
                (!self.openverse_acquire_attempted.contains(&id)
                    && row["acquisition_eligible"] == true
                    && !self
                        .image_blocked_hosts
                        .contains(Self::public_image_source_host(url))
                    && !self.image_attempted_urls.contains(&source_url_key(url))
                    && !self.attempted_source_urls.contains(&source_url_key(url)))
                .then_some(id)
            })
            .collect()
    }
    fn remaining_browser_ids(&self) -> Vec<u16> {
        if self.browser_provider_blocked
            || self.remaining_unique_image_slots() == 0
            || self.browser_open_attempted.len() >= 3
        {
            return vec![];
        }
        self.browser_leads
            .iter()
            .filter(|(id, l)| {
                !self.browser_open_attempted.contains(id)
                    && !self
                        .image_attempted_urls
                        .contains(&source_url_key(&l.preview_url))
                    && !self
                        .image_attempted_urls
                        .contains(&source_url_key(&l.page_url))
                    && !self
                        .browser_attempted_urls
                        .contains(&source_url_key(&l.preview_url))
                    && !self
                        .browser_attempted_urls
                        .contains(&source_url_key(&l.page_url))
            })
            .map(|(id, _)| *id)
            .collect()
    }
    fn browser_open_failure(
        &self,
        id: u16,
        prep: &Value,
        reason: &str,
        status: Option<u16>,
    ) -> Result<Value> {
        let remaining = self.remaining_browser_ids();
        let r = json!({"schema":"tomoai.browser-image-open/1","state":"selected_public_result_not_observed_no_replay",
            "disclosure_sha256":prep["disclosure_sha256"],"http_status":status,
            "verified_http_successes":u8::from(status==Some(200)),"retry_allowed":false,
            "provider_blocked":self.browser_provider_blocked,"diagnostic":reason});
        let reply = json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"browser_open_image","lead_id":id,
            "receipt":r,"unconsumed_browser_lead_ids":remaining,"remaining_browser_open_attempts":if self.browser_provider_blocked{0}else{3usize.saturating_sub(self.browser_open_attempted.len())},
            "raw_bytes_exposed":false,"execution_authorized":false,"provider_egress_authorized":false});
        self.save_research_artifact(
            &format!("browser-image-open-attempt-{id}.json"),
            &as_bytes(&json!({"disclosure":prep,"receipt":reply})),
        )?;
        Ok(reply)
    }
    fn browser_search(
        &mut self,
        alias: Option<(u64, crate::reference_identity::WikiLanguage)>,
        deadline: Instant,
    ) -> Result<Value> {
        if self.browser.is_none() || self.browser_searched {
            return Err(denied(
                "browser image search unavailable or consumed; no replay",
            ));
        }
        let base = prepare_public_discovery(&self.base)?;
        let original = base["disclosure_manifest"]["public_query"]
            .as_str()
            .ok_or_else(|| bad("public subject absent"))?;
        let (query, candidate) = match alias {
            Some((id, lang)) => {
                let (_, title, _) = self
                    .selected_image_query(Some(id), Some(lang))?
                    .ok_or_else(|| bad("actual page alias absent"))?;
                (
                    title.clone(),
                    json!({"page_id":id,"language":lang,"title":title,"subject_identity_verified":false}),
                )
            }
            None => (original.to_owned(), Value::Null),
        };
        if query.is_empty() || query.chars().count() > 160 || query.chars().any(|c| c.is_control())
        {
            return Err(bad("bounded actual public search query required"));
        }
        let manifest = json!({"schema":"tomoai.browser-image-search-disclosure/1","provider":"bing_regular_public_images",
            "original_goal_sha256":self.original_sha,"original_public_subject":original,"public_query":query,
            "candidate_selection":candidate,"maximum_candidates":8,"browser_fresh_unauthenticated":true});
        let prep = json!({"disclosure_manifest":manifest,"disclosure_sha256":crate::agent_loop::hash(&as_bytes(&manifest))});
        ensure_time(deadline, 20)?;
        let approved = self.grant(Phase::BrowserImages, &prep)?;
        ensure_time(deadline, 20)?;
        self.browser_searched = true;
        let outcome = match self.browser.as_mut().unwrap().search(&query, deadline) {
            Ok(outcome) => outcome,
            Err(fault) => {
                self.browser_provider_blocked = self.browser.as_ref().unwrap().provider_blocked();
                let diagnostic: String = fault
                    .message
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(180)
                    .collect();
                let r = json!({"schema":"tomoai.browser-image-search/1","state":"browser_search_unavailable_no_replay","http_status":null,"verified_http_successes":0,"returned_result_count":0,"admitted_candidate_count":0,"leads":[],"provider_blocked":self.browser_provider_blocked,"diagnostic":diagnostic,"code":fault.code,"disclosure_sha256":approved,"retry_allowed":false,"identity_verified":false,"raw_media_egress_authorized":false});
                self.save_research_artifact("browser-image-search-receipt.json",&as_bytes(&json!({"disclosure":prep,"receipt":r,"host_only_selected_url_ledger":[],"raw_metadata_provider_egress_authorized":false})))?;
                return Ok(
                    json!({"schema":"tomoai.public-research-tool-receipt/1","operation":if alias.is_some(){"browser_images_for_alias"}else{"browser_images"},"receipt":r,"execution_authorized":false,"metadata_untrusted":true}),
                );
            }
        };
        let returned = outcome.leads.len();
        if returned > 8 {
            return Err(bad("browser search result exceeds declared candidate cap"));
        }
        let good = outcome.observed_http_status == Some(200)
            && outcome.fresh_unauthenticated_browser
            && !outcome.blocked_or_challenge;
        let mut rows = vec![];
        let mut seen = BTreeSet::new();
        if good {
            for (i, lead) in outcome.leads.into_iter().enumerate() {
                if !valid_browser_lead(&lead) || !seen.insert(lead.preview_url.clone()) {
                    continue;
                }
                let id = (i + 1) as u16;
                // Keep actual preview URL host-side only, model selects the emitted ID.
                rows.push(json!({"lead_id":id,"title":lead.title,"source_page":lead.page_url,"displayed_domain":lead.displayed_domain,
                    "candidate_only":true,"identity_verified":false,"physical_photo_verified":false,"acquisition_eligible":true}));
                self.browser_leads.insert(id, lead);
            }
        }
        let state = if !good {
            "browser_blocked_or_unverified_no_replay"
        } else if rows.is_empty() {
            "no_candidates"
        } else {
            "image_candidates"
        };
        let r = json!({"schema":"tomoai.browser-image-search/1","state":state,"http_status":outcome.observed_http_status,
            "fresh_unauthenticated_browser":outcome.fresh_unauthenticated_browser,"blocked_or_challenge":outcome.blocked_or_challenge,
            "disclosure_sha256":approved,"returned_result_count":returned,"admitted_candidate_count":rows.len(),
            "verified_http_successes":u8::from(outcome.observed_http_status==Some(200)),"leads":rows,
            "raw_media_egress_authorized":false,"retry_allowed":false,"identity_verified":false});
        self.browser_provider_blocked = outcome.blocked_or_challenge
            || matches!(outcome.observed_http_status, Some(403 | 429))
            || self.browser.as_ref().unwrap().provider_blocked();
        let actual_selected_rows=self.browser_leads.iter().map(|(id,l)|json!({"lead_id":id,"title":l.title,"publisher_page_url":l.page_url,"preview_url":l.preview_url})).collect::<Vec<_>>();
        self.save_research_artifact("browser-image-search-receipt.json",&as_bytes(&json!({"disclosure":prep,"receipt":r,"host_only_selected_url_ledger":actual_selected_rows,"raw_metadata_provider_egress_authorized":false})))?;
        Ok(
            json!({"schema":"tomoai.public-research-tool-receipt/1","operation":if alias.is_some(){"browser_images_for_alias"}else{"browser_images"},
            "receipt":r,"execution_authorized":false,"metadata_untrusted":true}),
        )
    }
    fn browser_open(&mut self, id: u16, deadline: Instant) -> Result<Value> {
        if self.browser.is_none()
            || self.browser_candidate.is_some()
            || !self.remaining_browser_ids().contains(&id)
        {
            return Err(denied(
                "browser result unavailable, consumed, or provider blocked; no replay",
            ));
        }
        let lead = self
            .browser_leads
            .get(&id)
            .ok_or_else(|| bad("select actual current browser result lead_id"))?
            .clone();
        let manifest = json!({"schema":"tomoai.browser-image-open-disclosure/1","original_goal_sha256":self.original_sha,"lead_id":id,
            "publisher_page_url":lead.page_url,"selected_preview_url":lead.preview_url,"browser_fresh_unauthenticated":true});
        let prep = json!({"disclosure_manifest":manifest,"disclosure_sha256":crate::agent_loop::hash(&as_bytes(&manifest))});
        ensure_time(deadline, 20)?;
        let approved = self.grant(Phase::OpenBrowserImage, &prep)?;
        ensure_time(deadline, 20)?;
        self.browser_open_attempted.insert(id);
        self.image_attempted_urls
            .insert(source_url_key(&lead.page_url));
        self.image_attempted_urls
            .insert(source_url_key(&lead.preview_url));
        self.browser_attempted_urls
            .insert(source_url_key(&lead.page_url));
        self.browser_attempted_urls
            .insert(source_url_key(&lead.preview_url));
        let outcome = self.browser.as_mut().unwrap().open(&lead, deadline);
        self.browser_provider_blocked = self.browser.as_ref().unwrap().provider_blocked();
        let opened = match outcome {
            Ok(x) => x,
            Err(_) => {
                return self.browser_open_failure(
                    id,
                    &prep,
                    "selected_browser_result_not_observed",
                    None,
                )
            }
        };
        if opened.observed_page_url == lead.preview_url
            && (opened.blocked_or_challenge || matches!(opened.navigation_http_status, 403 | 429))
        {
            self.browser_provider_blocked = true;
        }

        let crate::source_receipt::SourceLocation::PublicHttps { url } = &opened.page_source.source
        else {
            return self.browser_open_failure(
                id,
                &prep,
                "browser_public_source_citation_missing",
                Some(opened.navigation_http_status),
            );
        };
        let actual_url = opened.observed_page_url.clone();
        if actual_url != lead.preview_url && actual_url != lead.page_url
            || url != &actual_url
            || opened.navigation_http_status != 200
            || !opened.ordinary_public_page_visible
            || !opened.fresh_unauthenticated_browser
            || opened.blocked_or_challenge
            || !matches!(
                opened.page_source.acquisition,
                crate::source_receipt::AcquisitionReceipt::CitationOnly { .. }
            )
            || opened.screenshot_bytes.is_empty()
            || opened.screenshot_bytes.len() > 4 * 1024 * 1024
        {
            return self.browser_open_failure(
                id,
                &prep,
                "ordinary_selected_public_photo_preview_unverified",
                Some(opened.navigation_http_status),
            );
        }
        if crate::source_receipt::validate_source_receipt(&opened.page_source).is_err() {
            return self.browser_open_failure(
                id,
                &prep,
                "invalid_public_page_citation",
                Some(opened.navigation_http_status),
            );
        }
        let (w, h, rgb) = match crate::reference_input::decode(&opened.screenshot_bytes) {
            Ok(x) => x,
            Err(_) => {
                return self.browser_open_failure(
                    id,
                    &prep,
                    "selected_preview_png_decode_failed",
                    Some(opened.navigation_http_status),
                )
            }
        };
        let encoded_sha256 = crate::agent_loop::hash(&opened.screenshot_bytes);
        let rgb_sha256 = crate::agent_loop::hash(&rgb);
        if self.image_encoded_sha256.contains(&encoded_sha256)
            || self.image_rgb_sha256.contains(&rgb_sha256)
        {
            return self.browser_open_failure(
                id,
                &prep,
                "duplicate_selected_public_image_content",
                Some(opened.navigation_http_status),
            );
        }
        let source_receipt = serde_json::to_vec(&opened.page_source)
            .map_err(|_| bad("browser source citation encoding"))?;
        let review = json!({"state":"ordinary_public_browser_screenshot_checked","lead_id":id,
            "publisher_page_url":lead.page_url,"observed_page_url":actual_url,"navigation_http_status":200,
            "source_receipt_sha256":crate::agent_loop::hash(&source_receipt),"encoded_sha256":encoded_sha256,
            "decoded_rgb_sha256":rgb_sha256,"dimensions_px":[w,h],"source_kind":"ordinary_public_browser_screenshot",
            "original_image_bytes_acquired":false,"source_identity_verified":false,"measurement_verified":false,
            "provider_egress_authorized":false,"execution_authorized":false});
        let screenshot_name = if self.browser_captured_count == 0 {
            "browser-selected-screenshot.png".into()
        } else {
            format!("browser-selected-screenshot-{id}.png")
        };
        let receipt_name = if self.browser_captured_count == 0 {
            "browser-image-open-receipt.json".into()
        } else {
            format!("browser-image-open-receipt-{id}.json")
        };
        self.save_research_artifact(&screenshot_name, &opened.screenshot_bytes)?;
        self.save_research_artifact(&receipt_name,&as_bytes(&json!({"disclosure":prep,"page_source_citation":opened.page_source,"local_image":review,"screenshot_file":screenshot_name,"original_image_bytes_acquired":false,"provider_egress_authorized":false})))?;
        if !self.remember_distinct_image(&encoded_sha256, &rgb_sha256) {
            return Err(bad("distinct public image budget exhausted"));
        }
        self.browser_captured_count += 1;
        self.browser_candidate = Some(AcquiredBrowserReferenceAsset {
            goal_sha256: self.original_sha.clone(),
            page_source: opened.page_source,
            observed_page_url: actual_url,
            publisher_page_url: lead.page_url,
            navigation_http_status: opened.navigation_http_status,
            ordinary_public_page_visible: opened.ordinary_public_page_visible,
            fresh_unauthenticated_browser: opened.fresh_unauthenticated_browser,
            blocked_or_challenge: opened.blocked_or_challenge,
            screenshot_bytes: opened.screenshot_bytes,
            encoded_sha256,
            rgb_sha256,
        });
        Ok(
            json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"browser_open_image","lead_id":id,"receipt":{
            "schema":"tomoai.browser-image-open/1","state":"public_browser_screenshot_acquired","disclosure_sha256":approved,
            "http_status":200,"verified_http_successes":1,"retry_allowed":false},
            "local_image":review,"unconsumed_browser_lead_ids":self.remaining_browser_ids(),"remaining_unique_image_slots":self.remaining_unique_image_slots(),"raw_bytes_exposed":false,"execution_authorized":false,"provider_egress_authorized":false}),
        )
    }
    fn unconsumed_acquire_lead_ids(&self) -> Vec<u16> {
        if self.acquire_attempted.len() >= 4 {
            return Vec::new();
        }
        let mut seen = self.attempted_source_urls.clone();
        self.links
            .iter()
            .filter_map(|(&id, row)| {
                if self.acquire_attempted.contains(&id) {
                    return None;
                }
                let url = row["url"].as_str()?;
                let req =
                    CatalogPublicAuthority.bind_source(url, &format!("research-source-{id}"))?;
                // Same production acquisition profile; this is only a candidate
                // hint and never replaces the later host disclosure approval.
                prepare_source_acquisition(&as_bytes(&req)).ok()?;
                seen.insert(source_url_key(url)).then_some(id)
            })
            .take(50)
            .collect()
    }
    // Exact next search choices from the same session. This is a hint, not a
    // grant, and never adds a caller-supplied query or invents an alias.
    fn image_search_options(&self) -> Value {
        let browser =
            self.browser.is_some() && !self.browser_searched && !self.browser_provider_blocked;
        let openverse = !self.openverse_attempted && !self.openverse_asset_provider_blocked;
        let commons = !self.commons_attempted
            && !self.commons_asset_provider_blocked
            && self.commons_acquire_attempted.is_empty();
        let commons_alias = !self.commons_alias_attempted
            && !self.commons_asset_provider_blocked
            && self.commons_acquire_attempted.is_empty()
            && (!self.commons_attempted || self.commons_success_without_eligible);
        let mut base_calls = Vec::new();
        let mut alias_operations = Vec::new();
        for (enabled, op) in [
            (browser, "browser_images"),
            (openverse, "openverse_images"),
            (commons, "commons_images"),
        ] {
            if enabled {
                base_calls.push(json!({"operation":op}));
            }
        }
        for (enabled, op) in [
            (browser, "browser_images_for_alias"),
            (openverse, "openverse_images_for_alias"),
            (commons_alias, "commons_images_for_alias"),
        ] {
            if enabled {
                alias_operations.push(op);
            }
        }
        let mut aliases = Vec::new();
        if !alias_operations.is_empty() {
            for row in self
                .identity_report
                .iter()
                .flat_map(|r| r.candidates.iter())
            {
                for alias in &row.page_language_aliases {
                    if let Ok(Some((page_id, title, Some(language)))) =
                        self.selected_image_query(Some(row.page.page_id), Some(alias.language))
                    {
                        aliases.push(json!({"page_id":page_id,"language":language,"title":title}));
                    }
                }
            }
        }
        json!({"original_subject_calls":base_calls,"alias_operations":if aliases.is_empty(){Vec::new()}else{alias_operations},"actual_page_aliases":aliases})
    }
    fn identity_operation_options(&self) -> Vec<Value> {
        use crate::reference_identity::{IdentityKind, RegistryKind};
        let mut calls = Vec::new();
        for c in self
            .identity_report
            .iter()
            .flat_map(|r| r.candidates.iter())
            .filter(|c| c.kind == IdentityKind::Building)
        {
            let id = c.page.page_id;
            if !self.summary_attempted {
                calls.push(json!({"operation":"describe_building","page_id":id}));
            }
            if !self.category_attempted
                && !self.commons_asset_provider_blocked
                && self.commons_acquire_attempted.is_empty()
                && crate::reference_identity_media::selected_category(c).is_ok()
            {
                calls.push(json!({"operation":"identity_media","page_id":id}));
            }
            if !self.registry_attempted
                && !c
                    .registry_conflicts
                    .contains(&RegistryKind::UnescoWorldHeritage)
                && c.registry_claims
                    .iter()
                    .filter(|r| r.registry == RegistryKind::UnescoWorldHeritage)
                    .count()
                    == 1
            {
                calls.push(json!({"operation":"verify_registry","page_id":id}));
            }
        }
        calls
    }
    fn image_alias_search(
        &mut self,
        provider: &str,
        page_id: u64,
        language: crate::reference_identity::WikiLanguage,
        deadline: Instant,
    ) -> Result<Value> {
        let alias = self.selected_image_query(Some(page_id), Some(language));
        let use_original = alias.is_err()
            && self.original_public_photo_requested
            && self.image_search_options()["original_subject_calls"]
                .as_array()
                .is_some_and(|calls| calls.iter().any(|c| c["operation"] == provider));
        if !use_original {
            alias?;
        }
        // Route an invalid alias to a never-attempted search of the already
        // approved original public subject, never a guessed language/URL.
        // Each base method still performs its own exact host approval, time and
        // single-consumption checks. No fallback after a transport failure.
        let mut result = match provider {
            "browser_images" => {
                self.browser_search((!use_original).then_some((page_id, language)), deadline)?
            }
            "commons_images" => {
                self.commons_search((!use_original).then_some((page_id, language)), deadline)?
            }
            "openverse_images" => self.openverse_search(
                (!use_original).then_some(page_id),
                (!use_original).then_some(language),
                deadline,
            )?,
            _ => return Err(bad("unknown image search provider")),
        };
        if use_original {
            result["image_query_fallback"] = json!({"requested_operation":format!("{provider}_for_alias"),"executed_operation":provider,"reason":"alias_not_returned_for_selected_page","original_public_subject_only":true,"guessed_alias_used":false});
        }
        Ok(result)
    }
    pub fn call(&mut self, b: &[u8], deadline: Instant) -> Result<Value> {
        let mut result = self.call_inner(b, deadline)?;
        result["image_search_options"] = self.image_search_options();
        result["identity_operation_options"] = json!(self.identity_operation_options());
        Ok(result)
    }
    fn call_inner(&mut self, b: &[u8], deadline: Instant) -> Result<Value> {
        if !self.armed {
            return Err(denied("public research not bound to user goal"));
        }
        let v = strict_json_bounded(b, 512)
            .map_err(|_| bad("bounded strict public research action required"))?;
        let row = v
            .as_object()
            .ok_or_else(|| bad("named public research action required"))?;
        let fields = match v["operation"].as_str() {
            Some("search") => &["operation"][..],
            Some("discover_authority") => &["operation", "provider"][..],
            Some("fetch_catalog_record") => &["operation", "lead_id"][..],
            Some("source_links")
            | Some("verify_registry")
            | Some("identity_media")
            | Some("describe_building") => &["operation", "page_id"][..],
            Some("acquire")
            | Some("source_attachments")
            | Some("derive_pdf")
            | Some("inspect_image") => &["operation", "lead_id"][..],
            Some("commons_images") | Some("openverse_images") | Some("browser_images") => {
                &["operation"][..]
            }
            Some("openverse_images_for_candidate") => &["operation", "page_id"][..],
            Some("openverse_images_for_alias")
            | Some("commons_images_for_alias")
            | Some("browser_images_for_alias") => &["operation", "page_id", "language"][..],
            Some("acquire_openverse_image") | Some("browser_open_image") => {
                &["operation", "lead_id"][..]
            }
            Some("acquire_commons_image") => &["operation", "page_id"][..],
            _ => return Err(bad("unknown public research operation")),
        };
        if row.len() != fields.len() || !fields.iter().all(|k| row.contains_key(*k)) {
            return Err(bad(&format!(
                "public research action requires exactly [{}]; no extra fields",
                fields.join(", ")
            )));
        }
        match serde_json::from_value(v).map_err(|_| bad("invalid public research action value; use the offered provider enum or a returned JSON integer page_id/lead_id"))? {
            Action::DiscoverAuthority { provider } => {
                use crate::reference_authority_catalog as catalog;
                use crate::reference_identity::IdentityTransportFailure as Fail;
                if self.catalog_attempted.contains(&provider) {
                    return Err(bad("authority catalog already consumed"));
                }
                let original = prepare_public_discovery(&self.base)?;
                let query = original["disclosure_manifest"]["public_query"]
                    .as_str()
                    .ok_or_else(|| bad("public subject label missing"))?;
                let request = catalog::CatalogRequest::new(provider, query, None)?;
                let manifest = json!({
                    "schema":"tomoai.authority-catalog-disclosure/1",
                    "original_goal_sha256":self.original_sha,
                    "public_query":query,
                    "provider":provider,
                    "endpoint":request.endpoint(),
                    "query_parameters":request.params(),
                    "max_transport_calls":1,
                    "max_response_bytes":catalog::MAX_BYTES,
                    "timeout_seconds":catalog::TIMEOUT_SECONDS,
                    "candidate_only":true
                });
                let prepared = json!({"disclosure_manifest":manifest,
                    "disclosure_sha256":crate::agent_loop::hash(&as_bytes(&manifest))});
                ensure_time(deadline, catalog::TIMEOUT_SECONDS)?;
                let approval = self.grant(Phase::AuthorityCatalog, &prepared)?;
                ensure_time(deadline, catalog::TIMEOUT_SECONDS)?;
                self.catalog_attempted.insert(provider);
                let mut carrier =
                    crate::reference_identity_transport::PinnedIdentityTransport::new(
                        &self.curl,
                        &self.curl_sha,
                    )
                    .map_err(|_| bad("pinned authority catalog transport unavailable"))?;
                let result = carrier.authority_catalog(
                    &request,
                    deadline.min(Instant::now() + Duration::from_secs(catalog::TIMEOUT_SECONDS)),
                );
                let report = match result {
                    Ok(response) => {
                        let parsed =
                            catalog::parse_catalog(&request, response.http_status, &response.body);
                        if provider == catalog::Provider::Unesco {
                            self.catalog_ledger =
                                CatalogLedger::admit(&self.original_sha, &approval, &parsed);
                        }
                        serde_json::to_value(parsed)
                            .map_err(|_| bad("catalog report serialization"))?
                    }
                    Err(e) => json!({
                        "schema":"tomoai.reference-authority-catalog/1","provider":provider,
                        "state":match e { Fail::Timeout=>"timeout", Fail::TooLarge=>"too_large", Fail::Unavailable=>"transport_unavailable" },
                        "http_status":null,"response_sha256":null,"reported_total":null,"candidates":[],
                        "identity_verified":false,"rights_verified":false,"geometry_verified":false,
                        "model_authorized":false,"source_bytes_acquired":false
                    }),
                };
                Ok(json!({"schema":"tomoai.public-research-tool-receipt/1",
                    "operation":"discover_authority","state":report["state"],
                    "catalog_report":report,"registry_leads":if provider==catalog::Provider::Unesco{self.catalog_ledger.as_ref().map(|l|l.leads()).unwrap_or_default()}else{vec![]},"disclosure_sha256":approval,
                    "transport_attempts":1,"retry_allowed":false,
                    "metadata_untrusted":true,"execution_authorized":false,
                    "source_bytes_acquired":false}))
            }
            Action::FetchCatalogRecord { lead_id } => {
                if self.catalog_registry_attempted {
                    return Err(bad("selected catalog registry already consumed"));
                }
                let l = self
                    .catalog_ledger
                    .as_ref()
                    .ok_or_else(|| bad("same-run UNESCO catalog leads required"))?;
                let property = l.property(&self.original_sha, lead_id)?.to_owned();
                let url = crate::reference_subject_scope::unesco_record_url(&property)?;
                let manifest = json!({"schema":"tomoai.catalog-registry-disclosure/1",
                    "original_goal_sha256":self.original_sha,"lead_id":lead_id,
                    "catalog_disclosure_sha256":l.disclosure_sha,"catalog_response_sha256":l.response_sha,
                    "endpoint":url,"max_response_bytes":256*1024,"timeout_seconds":15,"candidate_only":true});
                let prep = json!({"disclosure_manifest":manifest,"disclosure_sha256":crate::agent_loop::hash(&as_bytes(&manifest))});
                let seconds = if self.registry_cache.by_url.contains_key(&url) {
                    0
                } else {
                    15
                };
                ensure_time(deadline, seconds)?;
                let approved = self.grant(Phase::CatalogOfficialRecord, &prep)?;
                ensure_time(deadline, seconds)?;
                self.catalog_registry_attempted = true;
                let (memo, reused) =
                    self.registry_artifact(&property, &approved, true, deadline)?;
                match memo {
                    RegistryMemo::Consumed {
                        state,
                        http_status,
                        observed_bytes,
                        response_sha,
                    } => Ok(
                        json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"fetch_catalog_record","state":state,"http_status":http_status,
                        "response_bytes":observed_bytes,"response_sha256":response_sha,"transport_attempts":u8::from(!reused),"reused":reused,"retry_allowed":false,"identity_verified":false,"execution_authorized":false}),
                    ),
                    RegistryMemo::Ready(raw) => {
                        let record = crate::reference_subject_scope::official_registry_candidate(
                            &property,
                            &raw.receipt,
                            &raw.raw,
                        )?;
                        Ok(
                            json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"fetch_catalog_record","state":"official_record_retrieved",
                            "official_registry_record":record,"http_status":200,"response_sha256":crate::agent_loop::hash(&raw.raw),
                            "fetch_disclosure_sha256":raw.fetched_disclosure_sha,"use_disclosure_sha256":approved,
                            "transport_attempts":u8::from(!reused),"reused":reused,"retry_allowed":false,"identity_verified":false,
                            "source_material_acquired":false,"execution_authorized":false}),
                        )
                    }
                }
            }
            Action::Search => {
                if self.search_attempted {
                    return Err(bad("public search already consumed"));
                }
                let prep = prepare_public_discovery(&self.base)?;
                ensure_time(deadline, 15)?;
                let approved = self.grant(Phase::Search, &prep)?;
                ensure_time(deadline, 15)?;
                self.search_attempted = true;
                let r = run_public_discovery(&self.base, &self.curl, &self.curl_sha, &approved)?;
                if r["state"] == "search_leads"
                    && r["disclosure_sha256"] == approved
                    && r["verified_http_successes"] == 1
                {
                    self.search_report = Some(r.clone());
                    // Hydrate actual candidate IDs, not an unverified title guess. The original
                    // authority must approve this separate bounded public disclosure.
                    let pages = r["candidates"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|x| {
                            serde_json::from_value::<crate::reference_identity::PageCandidate>(
                                json!({"language":x["language"],"page_id":x["page_id"]}),
                            )
                            .ok()
                        })
                        .collect::<Vec<_>>();
                    if !pages.is_empty()
                        && deadline.saturating_duration_since(Instant::now())
                            > Duration::from_secs(46)
                    {
                        let manifest = json!({"schema":"tomoai.identity-disclosure/1","original_goal_sha256":self.original_sha,"candidate_pages":pages,"max_transport_calls":crate::reference_identity::MAX_IDENTITY_CALLS,"max_response_bytes":crate::reference_identity::MAX_IDENTITY_RESPONSE_BYTES,"shared_timeout_seconds":45});
                        let prepared = json!({"disclosure_sha256":crate::agent_loop::hash(&as_bytes(&manifest)),"disclosure_manifest":manifest});
                        if self.authority.permit(Phase::Identity, &prepared) {
                            if let Ok(mut carrier) =
                                crate::reference_identity_transport::PinnedIdentityTransport::new(
                                    &self.curl,
                                    &self.curl_sha,
                                )
                            {
                                self.identity_report = crate::reference_identity::resolve_identity(
                                    &pages,
                                    &mut carrier,
                                )
                                .ok();
                            }
                        }
                    }
                }
                Ok(
                    json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"search","receipt":r,"identity_report":self.identity_report,"execution_authorized":false,"metadata_untrusted":true}),
                )
            }
            Action::DescribeBuilding { page_id } => {
                use crate::reference_identity::IdentityKind;
                if self.summary_attempted {
                    return Err(bad("public page description already consumed"));
                }
                let r = self
                    .identity_report
                    .as_ref()
                    .ok_or_else(|| bad("actual identity report first"))?;
                let c = r
                    .candidates
                    .iter()
                    .find(|c| c.page.page_id == page_id && c.kind == IdentityKind::Building)
                    .cloned()
                    .ok_or_else(|| bad("select actual compatible building page ID"))?;
                let manifest = json!({"schema":"tomoai.identity-summary-disclosure/1","original_goal_sha256":self.original_sha,"page_id":page_id,"language":c.page.language,"qid":c.qid,"max_transport_calls":1,"max_response_bytes":262144,"character_limit":1200,"timeout_seconds":15});
                let prep = json!({"disclosure_sha256":crate::agent_loop::hash(&as_bytes(&manifest)),"disclosure_manifest":manifest});
                let _approval = self.grant(Phase::IdentitySummary, &prep)?;
                ensure_time(deadline, 15)?;
                self.summary_attempted = true;
                let mut carrier =
                    crate::reference_identity_transport::PinnedIdentityTransport::new(
                        &self.curl,
                        &self.curl_sha,
                    )
                    .map_err(|_| bad("identity summary carrier unavailable"))?;
                let summary =
                    crate::reference_identity_summary::resolve_identity_summary(&c, &mut carrier)?;
                let description = serde_json::to_value(summary)
                    .map_err(|_| bad("identity summary report encoding"))?;
                Ok(
                    json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"describe_building","state":description["state"],"identity_summary":description,"execution_authorized":false,"metadata_untrusted":true}),
                )
            }
            Action::IdentityMedia { page_id } => {
                use crate::reference_identity::IdentityKind;
                if self.commons_asset_provider_blocked || self.category_attempted || !self.commons_acquire_attempted.is_empty() {
                    return Err(bad(
                        "identity media already consumed or image already acquired",
                    ));
                }
                let report = self
                    .identity_report
                    .as_ref()
                    .ok_or_else(|| bad("actual identity candidate report required"))?;
                let c = report
                    .candidates
                    .iter()
                    .find(|c| c.page.page_id == page_id && c.kind == IdentityKind::Building)
                    .cloned()
                    .ok_or_else(|| bad("select a compatible returned building page ID"))?;
                let manifest = json!({"schema":"tomoai.identity-media-disclosure/1","original_goal_sha256":self.original_sha,"page_id":page_id,"qid":c.qid,"commons_sitelinks":c.sitelinks.iter().filter(|s|s.site==crate::reference_identity::IdentitySite::Commons).collect::<Vec<_>>(),"max_transport_calls":crate::reference_identity_media::MAX_MEDIA_METADATA_CALLS,"max_response_bytes":262144,"shared_timeout_seconds":crate::reference_identity_media::MEDIA_METADATA_TIMEOUT.as_secs()});
                let prep = json!({"disclosure_sha256":crate::agent_loop::hash(&as_bytes(&manifest)),"disclosure_manifest":manifest});
                let _approval = self.grant(Phase::IdentityMedia, &prep)?;
                ensure_time(
                    deadline,
                    crate::reference_identity_media::MEDIA_METADATA_TIMEOUT.as_secs(),
                )?;
                self.category_attempted = true;
                let mut carrier =
                    crate::reference_identity_transport::PinnedIdentityTransport::new(
                        &self.curl,
                        &self.curl_sha,
                    )
                    .map_err(|_| bad("identity media carrier unavailable"))?;
                let media =
                    crate::reference_identity_media::resolve_identity_media(&c, &mut carrier)?;
                self.commons_asset_provider_blocked=media.calls.iter().any(|c|matches!(c.http_status,Some(403|429)));
                self.commons_rows.clear();
                for row in &media.candidates {
                    if let Some(lead) = media.eligible_lead(row.page_id) {
                        self.commons_rows.insert(row.page_id, lead.clone());
                    }
                }
                let summary = serde_json::to_value(&media)
                    .map_err(|_| bad("identity media report encoding"))?;
                self.commons_sha = Some(crate::agent_loop::hash(&as_bytes(&summary)));
                Ok(
                    json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"identity_media","state":summary["state"],"identity_media_report":summary,"execution_authorized":false,"metadata_untrusted":true}),
                )
            }
            Action::VerifyRegistry { page_id } => {
                use crate::reference_identity::{IdentityKind, RegistryKind};
                if self.registry_attempted {
                    return Err(bad("official registry lookup already consumed"));
                }
                let report = self
                    .identity_report
                    .as_ref()
                    .ok_or_else(|| bad("actual identity candidate report required"))?;
                let candidate = report
                    .candidates
                    .iter()
                    .find(|x| x.page.page_id == page_id && x.kind == IdentityKind::Building)
                    .cloned()
                    .ok_or_else(|| bad("actual compatible building candidate required"))?;
                let report_sha = crate::agent_loop::hash(
                    &serde_json::to_vec(report).map_err(|_| bad("identity report encoding"))?,
                );
                if candidate
                    .registry_conflicts
                    .contains(&RegistryKind::UnescoWorldHeritage)
                {
                    return Err(bad("conflicting registry claims"));
                }
                let claims = candidate
                    .registry_claims
                    .iter()
                    .filter(|x| x.registry == RegistryKind::UnescoWorldHeritage)
                    .collect::<Vec<_>>();
                if claims.len() != 1 {
                    return Err(bad(
                        "one unconflicted supported official registry index required",
                    ));
                }
                let id = &claims[0].identifier;
                let property = id
                    .split(|c: char| !c.is_ascii_digit())
                    .next()
                    .ok_or_else(|| bad("invalid registry index"))?;
                let component = (id.as_str() != property).then_some(id.as_str());
                let url = crate::reference_subject_scope::unesco_record_url(property)?;
                let manifest = json!({"schema":"tomoai.official-identity-disclosure/1","candidate_report_sha256":report_sha,"original_goal_sha256":self.original_sha,"page_id":page_id,"endpoint":url,"max_response_bytes":256*1024,"timeout_seconds":15});
                let prep = json!({"disclosure_sha256":crate::agent_loop::hash(&as_bytes(&manifest)),"disclosure_manifest":manifest});
                let seconds = if self.registry_cache.by_url.contains_key(&url) {
                    0
                } else {
                    15
                };
                ensure_time(deadline, seconds)?;
                let approved = self.grant(Phase::OfficialIdentity, &prep)?;
                ensure_time(deadline, seconds)?;
                self.registry_attempted = true;
                let (memo, reused) =
                    self.registry_artifact(property, &approved, false, deadline)?;
                let RegistryMemo::Ready(OfficialRaw {
                    receipt,
                    raw,
                    fetched_disclosure_sha,
                }) = memo
                else {
                    let RegistryMemo::Consumed {
                        state,
                        http_status,
                        observed_bytes,
                        response_sha,
                    } = memo
                    else {
                        unreachable!()
                    };
                    return Ok(
                        json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"verify_registry","state":state,"http_status":http_status,
                        "response_bytes":observed_bytes,"response_sha256":response_sha,"transport_attempts":u8::from(!reused),"reused":reused,"retry_allowed":false,"execution_authorized":false}),
                    );
                };
                self.subject_scope = crate::reference_subject_scope::bind_identity_candidate(
                    &candidate,
                    &report_sha,
                    &self.original_sha,
                    property,
                    component,
                    &receipt,
                    &raw,
                )
                .ok();
                let scope = self
                    .subject_scope
                    .as_ref()
                    .map(|s| json!({"scope":s,"scope_sha256":s.fingerprint()}));
                Ok(
                    json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"verify_registry","state":if scope.is_some(){"official_subject_scope_bound"}else{"official_subject_scope_unresolved"},"http_status":200,"response_sha256":crate::agent_loop::hash(&raw),"subject_scope":scope,"fetch_disclosure_sha256":fetched_disclosure_sha,"use_disclosure_sha256":approved,"transport_attempts":u8::from(!reused),"reused":reused,"retry_allowed":false,"execution_authorized":false,"measurement_verified":false}),
                )
            }
            Action::SourceLinks { page_id } => {
                if self.identity_report.as_ref().is_some_and(|report| {
                    report.candidates.iter().any(|c| {
                        c.page.page_id == page_id
                            && matches!(
                                c.kind,
                                crate::reference_identity::IdentityKind::Place
                                    | crate::reference_identity::IdentityKind::Disambiguation
                            )
                    })
                }) {
                    return Err(bad("known place or disambiguation is not the named building; choose a compatible actual candidate"));
                }
                if self.links_attempted {
                    return Err(bad("source link traversal already consumed"));
                }
                let r = self
                    .search_report
                    .as_ref()
                    .ok_or_else(|| bad("previous actual successful search required"))?;
                if !r["candidates"].as_array().is_some_and(|xs| {
                    xs.iter()
                        .filter(|x| x["page_id"].as_u64() == Some(page_id))
                        .count()
                        == 1
                }) {
                    return Err(bad("page not in this session actual search"));
                }
                // The selected ordinary article itself is a secondary source candidate,
                // even when no primary link is admitted. No identity promotion.
                let article = selected_secondary_article(r, page_id);
                let b = as_bytes(
                    &json!({"schema":"tomoai.public-source-link-request/1","search_report_json":r.to_string(),"selected_page_id":page_id}),
                );
                let prep = prepare_public_source_links(&b)?;
                ensure_time(deadline, 15)?;
                let approved = self.grant(Phase::Links, &prep)?;
                ensure_time(deadline, 15)?;
                self.links_attempted = true;
                let r = run_public_source_links(&b, &self.curl, &self.curl_sha, &approved)?;
                let mut leads = Vec::new();
                if r["state"] == "source_leads"
                    && r["disclosure_sha256"] == approved
                    && r["verified_http_successes"] == 1
                {
                    for (i, item) in r["links"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .take(50)
                        .enumerate()
                    {
                        let id = (i + 1) as u16;
                        self.links.insert(id, item.clone());
                        let url = item["url"].as_str().unwrap_or("");
                        let path_hint = url
                            .strip_prefix("https://")
                            .and_then(|u| u.split_once('/').map(|(_, p)| p))
                            .unwrap_or("")
                            .split(['?', '#'])
                            .next()
                            .unwrap_or("")
                            .chars()
                            .filter(|c| !c.is_control())
                            .take(100)
                            .collect::<String>();
                        // Built-in catalog hint only. Actual host authority still decides and verifies on acquire.
                        let supported = CatalogPublicAuthority
                            .bind_source(url, &format!("research-source-{id}"))
                            .is_some_and(|req|prepare_source_acquisition(&as_bytes(&req)).is_ok());
                        leads.push(json!({"lead_id":id,"host":item["host"],"path_hint":path_hint,"catalog_profile_hint":supported,"candidate_only":true}));
                    }
                }
                if let Some(article)=article {
                    if let Some(id)=(51u16..=64).rev().find(|id| !self.links.contains_key(id)) {
                        self.links.insert(id,article.clone());
                        leads.push(json!({"lead_id":id,"host":article["host"],"path_hint":"selected public article",
                            "catalog_profile_hint":true,"candidate_only":true,"secondary_concept_source":true,
                            "subject_identity_verified":false,"measurement_verified":false}));
                    }
                }
                let local_rows=self.links.iter().map(|(id,row)|json!({"lead_id":id,"actual_source_candidate":row})).collect::<Vec<_>>();
                self.save_research_artifact("public-source-links-receipt.json",&as_bytes(&json!({"disclosure":prep,"receipt":r,"actual_leads":local_rows,"raw_metadata_provider_egress_authorized":false})))?;
                Ok(
                    json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"source_links","receipt":r,"leads":leads,"execution_authorized":false,"metadata_untrusted":true}),
                )
            }
            Action::CommonsImages => self.commons_search(None,deadline),
            Action::CommonsImagesForAlias {page_id,language} => self.image_alias_search("commons_images",page_id,language,deadline),
            Action::AcquireCommonsImage { page_id } => {
                if self.local_candidate_image.is_some() || !self.remaining_commons_image_ids().contains(&page_id) {
                    return Err(bad("Commons image selection consumed, unavailable, or provider blocked; choose another eligible actual image"));
                }
                let lead = self
                    .commons_rows
                    .get(&page_id)
                    .ok_or_else(|| bad("file not in actual current Commons results"))?
                    .clone();
                let req = crate::commons_image::request_for_verified_metadata(&lead)?;
                let url_key=source_url_key(req["url"].as_str().ok_or_else(||bad("Commons source URL absent"))?);
                if self.attempted_source_urls.contains(&url_key){return Err(bad("image source URL already consumed"));}
                let b = as_bytes(&req);
                let mut prep = prepare_source_acquisition(&b)?;
                if prep["disclosure_manifest"]["max_bytes"]
                    .as_u64()
                    .is_none_or(|n| n > 4 * 1024 * 1024)
                {
                    return Err(bad("image acquisition size limit"));
                }
                prep["actual_commons_metadata_sha256"] = json!(self.commons_sha);
                prep["selected_file_metadata"] = lead.clone();
                ensure_time(deadline, 60)?;
                let approved = self.grant(Phase::AcquireCommonsImage, &prep)?;
                ensure_time(deadline, 60)?;
                self.commons_acquire_attempted.insert(page_id);
                self.image_attempted_urls.insert(url_key.clone());
                self.attempted_source_urls.insert(url_key);
                let dest = self.root.join(format!("commons-{page_id}"));
                let r = run_source_acquisition(&b, &self.curl, &self.curl_sha, &approved, &dest)?;
                self.commons_asset_provider_blocked=matches!(r["http_status"].as_u64(),Some(403|429));
                if self.commons_asset_provider_blocked{self.image_blocked_hosts.insert(Self::public_image_source_host(req["url"].as_str().unwrap_or("")).to_owned());}
                let mut checked = if r["state"]=="source_bytes_acquired" {
                    self.remember_commons_candidate(&lead,&r,&dest).unwrap_or_else(|_|json!({"state":"local_decode_unverified_source_retained","physical_photo_verified":false,"execution_authorized":false}))
                } else {Value::Null};
                if checked.is_object(){checked["source_id"] = r["source_receipt"]["sourceId"].clone();}
                Ok(
                    json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"acquire_commons_image","page_id":page_id,"receipt":r,"local_image":checked,"unconsumed_commons_page_ids":self.remaining_commons_image_ids(),"remaining_unique_image_slots":self.remaining_unique_image_slots(),"image_provider_blocked":self.commons_asset_provider_blocked,"execution_authorized":false,"raw_bytes_exposed":false,"provider_egress_authorized":false,"rights_or_authority_verified":false}),
                )
            }
            Action::OpenverseImages => self.openverse_search(None,None, deadline),
            Action::OpenverseImagesForCandidate {page_id} => self.openverse_search(Some(page_id),None,deadline),
            Action::OpenverseImagesForAlias {page_id,language} => self.image_alias_search("openverse_images",page_id,language,deadline),
            Action::AcquireOpenverseImage {lead_id} => {
                if self.local_candidate_image.is_some() || !self.remaining_openverse_image_ids().contains(&lead_id) {return Err(bad("Openverse image selection consumed, unavailable, or provider blocked; choose another eligible actual image"));}
                let lead = self.openverse_rows.get(&lead_id).ok_or_else(||bad("choose actual same-run Openverse image lead_id"))?.clone();
                if lead["acquisition_eligible"] != true { return Err(bad("Openverse image is reference-only; choose a supported returned lead")); }
                let stored=crate::public_source_acquisition::bounded_file(&self.root.join("openverse-search-receipt.json"), 256*1024)?;
                if self.openverse_report_sha.as_deref()!=Some(crate::agent_loop::hash(&stored).as_str()){
                    return Err(bad("Openverse metadata receipt changed"));
                }
                let req = openverse_image::request_for_lead(&lead)?;
                let url_key=source_url_key(req["url"].as_str().ok_or_else(||bad("Openverse source URL absent"))?);
                if self.attempted_source_urls.contains(&url_key){return Err(bad("image source URL already consumed"));}
                let bytes = as_bytes(&req);
                let mut prep = crate::public_source_acquisition::prepare_openverse_source_acquisition(&bytes)?;
                prep["openverse_metadata_receipt_sha256"] = json!(self.openverse_report_sha);
                prep["actual_selected_metadata"] = lead.clone();
                ensure_time(deadline,60)?;
                let approved=self.grant(Phase::AcquireOpenverseImage,&prep)?;
                ensure_time(deadline,60)?;
                self.openverse_acquire_attempted.insert(lead_id);
                self.image_attempted_urls.insert(url_key.clone());
                self.attempted_source_urls.insert(url_key);
                let dest=self.root.join(format!("openverse-image-{lead_id}"));
                let r=crate::public_source_acquisition::run_openverse_source_acquisition(&bytes,&self.curl,&self.curl_sha,&approved,&dest)?;
                self.openverse_asset_provider_blocked=matches!(r["http_status"].as_u64(),Some(403|429));
                if self.openverse_asset_provider_blocked{self.image_blocked_hosts.insert(Self::public_image_source_host(req["url"].as_str().unwrap_or("")).to_owned());}
                let local = if r["state"]=="source_bytes_acquired"{
                    self.remember_openverse_candidate(&r,&dest,&lead).unwrap_or_else(|_|json!({"state":"local_decode_unverified_source_retained","physical_photo_verified":false,"execution_authorized":false}))
                }else{Value::Null};
                Ok(json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"acquire_openverse_image","lead_id":lead_id,"receipt":r,"local_image":local,
                    "unconsumed_openverse_lead_ids":self.remaining_openverse_image_ids(),"remaining_unique_image_slots":self.remaining_unique_image_slots(),"image_provider_blocked":self.openverse_asset_provider_blocked,
                    "reference_candidate":lead,"raw_bytes_exposed":false,"provider_egress_authorized":false,"execution_authorized":false,"rights_or_authority_verified":false}))
            }
            Action::BrowserImages=>self.browser_search(None,deadline),
            Action::BrowserImagesForAlias{page_id,language}=>self.image_alias_search("browser_images",page_id,language,deadline),
            Action::BrowserOpenImage{lead_id}=>self.browser_open(lead_id,deadline),
            Action::SourceAttachments { lead_id } => self.source_attachments(lead_id),
            Action::DerivePdf { lead_id } => self.derive_pdf(lead_id, deadline),
            Action::InspectImage { lead_id } => self.inspect_image(lead_id),
            Action::Acquire { lead_id } => {
                if self.acquire_attempted.contains(&lead_id) || self.acquire_attempted.len() >= 4 {
                    return Err(bad(
                        "source acquisition lead already consumed or run budget exhausted",
                    ));
                }
                let url = self
                    .links
                    .get(&lead_id)
                    .and_then(|v| v["url"].as_str())
                    .ok_or_else(|| bad("unknown source lead for this run"))?
                    .to_owned();
                let url_key = source_url_key(&url);
                if self.attempted_source_urls.contains(&url_key) {
                    return Err(bad("source URL already consumed"));
                }
                if let Some(parent) = self.links[&lead_id]["parent_lead_id"].as_u64() {
                    let parent =
                        u16::try_from(parent).map_err(|_| bad("attachment parent index"))?;
                    let (current, _) = self.retained_source(parent)?;
                    if self.links[&lead_id]["parent_sha256"] != current.raw_sha {
                        return Err(bad("attachment source parent pin differs"));
                    }
                }
                let source_id = format!("research-source-{lead_id}");
                let Some(mut req) = self.authority.bind_source(&url, &source_id) else {
                    return Ok(
                        json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"acquire","state":"citation_only_not_admitted_for_local_retrieval","lead_id":lead_id,"actual_network_calls":0,"execution_authorized":false}),
                    );
                };
                if req["url"] != url || req["source_id"] != source_id {
                    return Err(bad("host source binding differs from discovered source"));
                }
                if self.links[&lead_id]["secondary_concept_source"]==true {
                    req["title"]=self.links[&lead_id]["title"].clone();
                }
                let b = as_bytes(&req);
                let prep = prepare_source_acquisition(&b)?;
                let cap = prep["disclosure_manifest"]["max_bytes"]
                    .as_u64()
                    .ok_or_else(|| bad("source size budget absent"))?;
                if cap == 0
                    || cap > 16 * 1024 * 1024
                    || prep["disclosure_manifest"]["timeout_seconds"] != 60
                {
                    return Err(Fault::new(
                        ErrorCode::LimitExceeded,
                        "source acquisition exceeds scope",
                    ));
                }
                ensure_time(deadline, 60)?;
                let approved = self.grant(Phase::Acquire, &prep)?;
                ensure_time(deadline, 60)?;
                let directory = if self.acquire_attempted.is_empty() {
                    "public-research-source".to_owned()
                } else {
                    format!("public-research-source-{lead_id}")
                };
                self.acquire_attempted.insert(lead_id);
                self.attempted_source_urls.insert(url_key);
                let dest = self.root.join(&directory);
                let r = run_source_acquisition(&b, &self.curl, &self.curl_sha, &approved, &dest)?;
                self.remember_acquired(lead_id, directory.clone(), &r, &url)?;
                let textual_count = self
                    .acquired_sources
                    .values()
                    .filter(|s| matches!(s.media.as_str(), "text/html" | "application/pdf"))
                    .count();
                if textual_count > 1 {
                    self.envelope_facts = None;
                }
                let secondary=self.links[&lead_id]["secondary_concept_source"]==true || req["origin"].as_str().is_some_and(|v| v.starts_with("wikipedia_"));
                let envelope_candidate = !secondary && textual_count == 1
                    && r["state"] == "source_bytes_acquired"
                    && r["verified_http_successes"] == 1
                    && r["disclosure_sha256"] == approved
                    && r["extraction_state"] == "bounded_lexical_text_derived";
                let envelope_bytes_ok = envelope_candidate
                    && crate::public_source_acquisition::bounded_file(
                        &dest.join("source.bin"),
                        16 * 1024 * 1024,
                    )
                    .ok()
                    .is_some_and(|b| {
                        r["source_receipt"]["acquisition"]["sha256"] == crate::agent_loop::hash(&b)
                    })
                    && crate::public_source_acquisition::bounded_file(
                        &dest.join("derived-text.txt"),
                        16 * 1024 * 1024,
                    )
                    .ok()
                    .is_some_and(|b| r["derived"]["sha256"] == crate::agent_loop::hash(&b));
                if envelope_candidate {
                    self.envelope_facts = None;
                }
                let projected = if r["extraction_state"] == "bounded_lexical_text_derived" {
                    let (retained, _) = self.retained_source(lead_id)?;
                    match r["derived"]["sha256"].as_str() {
                        Some(pin) => self.project_numeric(&retained, pin).ok(),
                        None => None,
                    }
                } else {
                    None
                };
                let numeric_projection = match projected {
                    Some((projection, envelope)) => {
                        if envelope_candidate {
                            self.envelope_facts = if envelope_bytes_ok { envelope } else { None };
                        }
                        Some(projection)
                    }
                    None => {
                        if envelope_candidate {
                            self.envelope_facts = None;
                        }
                        None
                    }
                };
                let numeric_envelope = self.envelope_facts.as_ref().map(|f| f.summary()).unwrap_or_else(||json!({"state":"no_unambiguous_complete_reported_envelope","numeric_dimensions_bound":false,"survey_verified":false,"execution_authorized":false}));
                let mut result =
                    json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"acquire","receipt":r,"numeric_envelope":numeric_envelope,"numeric_observations":numeric_projection.as_ref().map(|v|&v["numeric_observations"]),"numeric_projection":numeric_projection,"lead_id":lead_id,"unconsumed_acquire_lead_ids":self.unconsumed_acquire_lead_ids(),"remaining_acquire_attempts":4usize.saturating_sub(self.acquire_attempted.len()),"execution_authorized":false,"raw_bytes_exposed":false, "rights_or_authority_verified":false});
                if let Some(projection)=numeric_projection.as_ref() {
                    self.numeric_source_projections.insert(lead_id,projection.clone());
                }
                if let Some(review)=self.numeric_cross_source_review()? {
                    result["numeric_cross_source_review"]=review;
                }
                let remaining=self.unconsumed_acquire_candidates();
                if !remaining.is_empty(){result["unconsumed_acquire_candidates"]=json!(remaining);}
                if secondary {
                    result["secondary_concept_source"]=json!(true);
                    if let Some(pin)=result["numeric_projection"]["derived_text_sha256"].as_str() {
                        if let Ok(Some(excerpt))=self.secondary_text_excerpt(lead_id,pin) {
                            result["secondary_text_excerpt"]=excerpt;
                        }
                    }
                }
                Ok(result)
            }
        }
    }
}
/// Construct only from one actually returned search page; caller has already
/// checked the selection against the current Session and known identity result.
/// A small exact fragment around architecture vocabulary in a retained public
/// article. It is not a verified fact, semantic measurement, or source instruction.
fn browser_public_host(url: &str) -> Option<&str> {
    if url.len() > 4096
        || !url.is_ascii()
        || url.bytes().any(|c| {
            c.is_ascii_control()
                || c.is_ascii_whitespace()
                || matches!(c, b'\\' | b'<' | b'>' | b'"' | b'`')
        })
    {
        return None;
    }
    let rest = url.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    if !host.contains('.')
        || host
            .rsplit('.')
            .next()
            .is_none_or(|x| !x.bytes().any(|b| b.is_ascii_lowercase()))
        || host.ends_with(".localhost")
        || host.ends_with(".onion")
        || host.ends_with(".test")
        || host.len() > 253
        || host.parse::<std::net::IpAddr>().is_ok()
        || host.ends_with(".local")
        || host.ends_with(".internal")
        || !host.split('.').all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        })
    {
        return None;
    }
    Some(host)
}
fn valid_browser_lead(lead: &BrowserImageLead) -> bool {
    !lead.title.trim().is_empty()
        && lead.title.chars().count() <= 200
        && !lead.title.chars().any(|c| c.is_control())
        && browser_public_host(&lead.page_url).is_some()
        && browser_public_host(&lead.preview_url) == Some("www.bing.com")
        && lead.preview_url.starts_with("https://www.bing.com/images/")
        && lead
            .displayed_domain
            .as_ref()
            .is_none_or(|x| x.len() <= 253 && !x.chars().any(|c| c.is_control()))
}

fn architecture_excerpt(text: &str) -> Option<(&str, usize, usize)> {
    static TERMS: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let terms=TERMS.get_or_init(||regex::Regex::new(r"(?i)\b(?:walls?|roofs?|columns?|fa[cç]ades?|floors?|slabs?|glazing|glass|courtyards?|terraces?|balcon(?:y|ies)|concrete|steel|stone|masonry|atriums?|windows?|panels?|murs?|toitures?|poteaux|colonnes?|façades?|étages?|dalles?|verre|béton|acier|pierre|muros?|cubiertas?|columnas?|fachadas?|plantas?|hormigón|vidrio|acero|piedra)\b|墙|柱|屋顶|屋面|立面|楼板|楼层|玻璃|庭院|阳台|窗|混凝土|钢材|石材").unwrap());
    let mut best: Option<(usize, usize, &str, usize)> = None;
    let mut offset = 0;
    for raw in text.split_inclusive('\n') {
        let line = raw.trim_end_matches(['\r', '\n']);
        if line.chars().count() >= 40 && !line.chars().any(|c| c.is_control()) {
            let mut matches = terms.find_iter(line);
            if let Some(first) = matches.next() {
                let score = 1 + matches.take(15).count();
                if best.as_ref().is_none_or(|b| score > b.0) {
                    best = Some((score, offset, line, first.start()));
                }
            }
        }
        offset += raw.len();
    }
    let (_, base, line, mid) = best?;
    let mut start = line[..mid]
        .char_indices()
        .rev()
        .take(32)
        .last()
        .map(|(i, _)| i)
        .unwrap_or(mid);
    if let Some((i, c)) = line[start..mid]
        .char_indices()
        .find(|(_, c)| c.is_whitespace())
    {
        start += i + c.len_utf8();
    }
    let quote = &line[start..];
    let cap = quote
        .char_indices()
        .nth(160)
        .map(|(i, _)| i)
        .unwrap_or(quote.len());
    static WORD: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let end = WORD
        .get_or_init(|| regex::Regex::new(r"\S+").unwrap())
        .find_iter(&quote[..cap])
        .nth(25)
        .map(|m| m.start())
        .unwrap_or(cap);
    let quote = quote[..end].trim_end();
    if quote.is_empty() || !terms.is_match(quote) {
        return None;
    }
    Some((quote, base + start, base + start + quote.len()))
}

fn selected_secondary_article(report: &Value, page_id: u64) -> Option<Value> {
    let rows = report["candidates"].as_array()?;
    let mut matches = rows
        .iter()
        .filter(|x| x["page_id"].as_u64() == Some(page_id));
    let row = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    let url = row["page_url"].as_str()?;
    let language = row["language"].as_str()?;
    let title = row["title"].as_str()?;
    let expected = format!("https://{language}.wikipedia.org/wiki/");
    let host = format!("{language}.wikipedia.org");
    if !url.starts_with(&expected) || !matches!(language, "zh" | "en" | "fr" | "nl" | "de" | "es") {
        return None;
    }
    let mut req = CatalogPublicAuthority.bind_source(url, "research-source-64")?;
    req["title"] = json!(title);
    prepare_source_acquisition(&as_bytes(&req)).ok()?;
    Some(
        json!({"url":url,"host":host,"title":title,"secondary_concept_source":true,"page_id":page_id}),
    )
}

/// Explicit standing permission for this original goal only. The pre-existing
/// acquisition origin parser still validates exact HTTPS host/path/media.
pub struct CatalogPublicAuthority;
impl ResearchAuthority for CatalogPublicAuthority {
    fn permit(&mut self, _: Phase, _: &Value) -> bool {
        true
    }
    fn bind_source(&mut self, url: &str, id: &str) -> Option<Value> {
        let host = url.strip_prefix("https://")?.split('/').next()?;
        let origin = match host {
            "www.docomomo.fr" => "docomomo_france",
            "zenodo.org" => "zenodo",
            "blogs.loc.gov" => "library_of_congress",
            "riunet.upv.es" => "upv_repository",
            "gdocu.upv.es" => "upv_editorial",
            "www.pop.culture.gouv.fr" => "french_culture_registry",
            "whc.unesco.org" => "unesco_world_heritage",
            "www.archdaily.com" => "arch_daily",
            "structurae.net" => "structurae",
            "images.adsttc.com" => "arch_daily_images",
            "zh.wikipedia.org" => "wikipedia_zh",
            "en.wikipedia.org" => "wikipedia_en",
            "fr.wikipedia.org" => "wikipedia_fr",
            "nl.wikipedia.org" => "wikipedia_nl",
            "de.wikipedia.org" => "wikipedia_de",
            "es.wikipedia.org" => "wikipedia_es",
            _ => return None,
        };
        let path = url.split('?').next()?.to_ascii_lowercase();
        let media = if path.ends_with(".pdf") {
            "pdf"
        } else if path.ends_with(".jpeg") || path.ends_with(".jpg") {
            "jpeg"
        } else if path.ends_with(".png") {
            "png"
        } else {
            "html"
        };
        Some(
            json!({"schema":"tomoai.public-source-acquisition/1","origin":origin,"url":url,"source_id":id,"publisher":host,"title":"Public link candidate (identity not verified)","media":media,"extraction":if media=="html" {"paragraphs_and_headings"}else{"none"},"rights":{"kind":"unknown"}}),
        )
    }
}

#[cfg(test)]
mod official_registry_tests {
    use super::*;
    use crate::source_receipt::{
        AcquisitionReceipt, Retention, RightsStatement, SourceLocation, SourceReceipt,
    };
    #[test]
    fn actual_selected_search_row_is_only_secondary_article_lead() {
        let report = json!({"candidates":[{"page_id":19,"language":"fr","title":"Un ouvrage public",
            "page_url":"https://fr.wikipedia.org/wiki/Un_ouvrage_public"}]});
        let row = selected_secondary_article(&report, 19).unwrap();
        assert_eq!(row["title"], "Un ouvrage public");
        assert_eq!(row["secondary_concept_source"], true);
        assert!(selected_secondary_article(&report, 20).is_none());
        let mut forged = report.clone();
        forged["candidates"][0]["page_url"] =
            json!("https://en.wikipedia.org/wiki/Un_ouvrage_public");
        assert!(selected_secondary_article(&forged, 19).is_none());
        let mut duplicate = report.clone();
        duplicate["candidates"]
            .as_array_mut()
            .unwrap()
            .push(report["candidates"][0].clone());
        assert!(selected_secondary_article(&duplicate, 19).is_none());
    }

    #[test]
    fn openverse_selection_requires_same_run_page_and_host_disclosure() {
        use std::sync::{Arc, Mutex};
        struct Deny(Arc<Mutex<Vec<Value>>>);
        impl ResearchAuthority for Deny {
            fn permit(&mut self, phase: Phase, p: &Value) -> bool {
                assert!(matches!(
                    phase,
                    Phase::OpenverseImages | Phase::CommonsImages
                ));
                self.0.lock().unwrap().push(p.clone());
                false
            }
            fn bind_source(&mut self, _: &str, _: &str) -> Option<Value> {
                None
            }
        }
        let captures = Arc::new(Mutex::new(Vec::new()));
        let root = std::env::temp_dir();
        let prompt = "上网找资料，帮我做蓝河市立图书馆的可调概念模型。";
        let mut s = Session::bind(
            prompt,
            root.join("never-called"),
            "0".repeat(64),
            root,
            Box::new(Deny(captures.clone())),
        )
        .unwrap();
        s.arm(prompt).unwrap();
        let deadline = Instant::now() + Duration::from_secs(90);
        let call = |s: &mut Session, args: Value| s.call(&as_bytes(&args), deadline);
        assert!(call(
            &mut s,
            json!({"operation":"openverse_images_for_candidate","page_id":7})
        )
        .is_err());
        assert!(call(
            &mut s,
            json!({"operation":"acquire_openverse_image","lead_id":1})
        )
        .is_err());
        assert!(captures.lock().unwrap().is_empty());
        s.search_report =
            Some(json!({"candidates":[{"page_id":7,"title":"Blue River City Library"}]}));
        assert!(call(
            &mut s,
            json!({"operation":"openverse_images_for_candidate","page_id":7,"query":"invented"})
        )
        .is_err());
        assert!(captures.lock().unwrap().is_empty());
        let e = call(
            &mut s,
            json!({"operation":"openverse_images_for_candidate","page_id":7}),
        )
        .unwrap_err();
        assert_eq!(e.code, ErrorCode::WriteNotAuthorized);
        let calls = captures.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0]["disclosure_manifest"]["public_query"],
            "Blue River City Library"
        );
        assert_eq!(
            calls[0]["disclosure_manifest"]["original_public_subject"],
            "蓝河市立图书馆"
        );
        drop(calls);
        use crate::reference_identity::{
            IdentityCandidate, IdentityKind, IdentityReason, IdentityReport, PageCandidate,
            PageLanguageAlias, WikiLanguage,
        };
        s.identity_report = Some(IdentityReport {
            schema: "tomoai.reference-identity-leads/1",
            candidates: vec![IdentityCandidate {
                page: PageCandidate {
                    language: WikiLanguage::Zh,
                    page_id: 7,
                },
                title: Some("Blue River City Library".into()),
                qid: Some("Q123".into()),
                kind: IdentityKind::Unknown,
                reason: IdentityReason::UnrecognizedClass,
                sitelinks: vec![],
                page_language_aliases: vec![PageLanguageAlias {
                    language: WikiLanguage::Fr,
                    title: "Bibliothèque de la rivière bleue".into(),
                }],
                page_aliases_more_not_requested: Some(false),
                registry_claims: vec![],
                registry_conflicts: vec![],
                wikidata_lastrevid: None,
                identity_verified: false,
            }],
            calls: vec![],
            transport_attempts: 0,
            selected_qid: None,
            identity_verified: false,
            execution_authorized: false,
        });
        assert!(call(
            &mut s,
            json!({"operation":"openverse_images_for_alias","page_id":7,"language":"en"})
        )
        .is_err());
        assert!(call(&mut s,json!({"operation":"openverse_images_for_alias","page_id":7,"language":"fr","query":"invented"})).is_err());
        assert_eq!(captures.lock().unwrap().len(), 1);
        let e = call(
            &mut s,
            json!({"operation":"openverse_images_for_alias","page_id":7,"language":"fr"}),
        )
        .unwrap_err();
        assert_eq!(e.code, ErrorCode::WriteNotAuthorized);
        let calls = captures.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(
            calls[1]["disclosure_manifest"]["public_query"],
            "Bibliothèque de la rivière bleue"
        );
        assert_eq!(
            calls[1]["disclosure_manifest"]["candidate_selection"]["page_link_language"],
            "fr"
        );
        assert_eq!(
            calls[1]["disclosure_manifest"]["candidate_selection"]["subject_match_verified"],
            false
        );
        assert!(!s.openverse_attempted);
        drop(calls);
        // A failed base transport must not license an alias replay. A successful
        // no-eligible query permits one genuinely distinct same-page alias.
        s.commons_attempted = true;
        let alias = json!({"operation":"commons_images_for_alias","page_id":7,"language":"fr"});
        assert!(call(&mut s, alias.clone()).is_err());
        assert_eq!(captures.lock().unwrap().len(), 2);
        s.commons_success_without_eligible = true;
        assert!(call(
            &mut s,
            json!({"operation":"commons_images_for_alias","page_id":8,"language":"fr"})
        )
        .is_err());
        assert!(call(
            &mut s,
            json!({"operation":"commons_images_for_alias","page_id":7,"language":"en"})
        )
        .is_err());
        assert!(call(&mut s,json!({"operation":"commons_images_for_alias","page_id":7,"language":"fr","query":"invented"})).is_err());
        assert_eq!(captures.lock().unwrap().len(), 2);
        assert_eq!(
            call(&mut s, alias.clone()).unwrap_err().code,
            ErrorCode::WriteNotAuthorized
        );
        let calls = captures.lock().unwrap();
        assert_eq!(calls.len(), 3);
        assert_eq!(
            calls[2]["disclosure_manifest"]["query_kind"],
            "file_full_text_alias"
        );
        assert_eq!(
            calls[2]["disclosure_manifest"]["public_query"],
            "Bibliothèque de la rivière bleue"
        );
        assert_eq!(
            calls[2]["disclosure_manifest"]["original_public_subject"],
            "蓝河市立图书馆"
        );
        assert!(!s.commons_alias_attempted);
    }
    #[test]
    fn structurae_actual_returned_structure_route_uses_existing_source_grant() {
        let req = CatalogPublicAuthority
            .bind_source(
                "https://structurae.net/structures/12345678",
                "research-source-9",
            )
            .unwrap();
        let p = prepare_source_acquisition(&as_bytes(&req)).unwrap();
        assert_eq!(p["disclosure_manifest"]["origin"], "structurae");
        assert_eq!(p["actual_network_calls"], 0);
        assert_eq!(p["operator_approval_required"], true);
        let req = CatalogPublicAuthority
            .bind_source("https://structurae.net/login", "research-source-9")
            .unwrap();
        assert!(prepare_source_acquisition(&as_bytes(&req)).is_err());
    }
    #[test]
    fn potential_conflicts_require_different_document_and_value_without_averaging() {
        let doc = |url: &str, sha: &str, value: i64| {
            json!({"source_url":url,"source_sha256":sha,"derived_text_sha256":"d".repeat(64),"total_observation_count":1,
            "numeric_observations":[{"role":"length","normalized_unit":"mm","normalized_value":value,"source_url":url,"original_source_sha256":sha,
                "entity_scope_hint":"building","number_byte_span":[3,8]}]})
        };
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let first = "https://example.org/a";
        let second = "https://example.com/b";
        let mut sources = BTreeMap::from([(1, doc(first, &a, 12000)), (2, doc(second, &b, 15000))]);
        let r = compare_reported_numeric_sources(&sources);
        assert_eq!(r["potential_conflict_count"], 1);
        assert_eq!(r["potential_conflicts"][0]["role"], "length");
        assert_eq!(
            r["potential_conflicts"][0]["reported_alternatives"][0]["normalized_value"],
            12000
        );
        assert_eq!(
            r["potential_conflicts"][0]["reported_alternatives"][1]["normalized_value"],
            15000
        );
        assert_eq!(r["publisher_independence_verified"], false);
        assert_eq!(r["measurement_verified"], false);
        assert_eq!(r["automatic_average_performed"], false);
        for other in [
            doc(second, &a, 15000),
            doc(first, &b, 15000),
            doc(second, &b, 12000),
        ] {
            sources.insert(2, other);
            assert_eq!(
                compare_reported_numeric_sources(&sources)["potential_conflict_count"],
                0
            );
        }
    }
    #[test]
    fn distinct_source_candidates_exclude_consumed_url_aliases_and_budget() {
        let root = std::env::temp_dir();
        let mut s = Session::bind(
            "上网找资料，帮我做蓝河市立图书馆的可调概念模型。",
            root.join("unused-carrier"),
            "0".repeat(64),
            root,
            Box::new(CatalogPublicAuthority),
        )
        .unwrap();
        let first = "https://blogs.loc.gov/law/2019/01/A/";
        let same = "https://blogs.loc.gov/law/2019/01/%41/";
        let next = "https://blogs.loc.gov/law/2019/01/B/";
        for (id, url) in [
            (1, first),
            (2, same),
            (3, next),
            (4, "https://unsupported.example/other"),
        ] {
            s.links.insert(id, json!({"url":url}));
        }
        s.acquire_attempted.insert(1);
        s.attempted_source_urls.insert(source_url_key(first));
        assert_eq!(s.unconsumed_acquire_lead_ids(), vec![3]);
        s.acquire_attempted.extend([5, 6, 7]);
        assert!(s.unconsumed_acquire_lead_ids().is_empty());
    }
    #[test]
    fn same_run_catalog_ledger_only_admits_typed_unesco_leads() {
        use crate::reference_authority_catalog::{parse_catalog, CatalogRequest, Provider};
        let r = CatalogRequest::new(Provider::Unesco, "Shared site", None).unwrap();
        let raw = as_bytes(&json!({"total_count":2,"results":[
         {"id_no":"120","name_en":"Shared site","iso_codes":["NL"],"components_count":2,"category_id":1,"date_end":null},
         {"id_no":"121","name_en":"Shared site","iso_codes":["BE"],"components_count":1,"category_id":1,"date_end":null}
        ]}));
        let report = parse_catalog(&r, 200, &raw);
        let l = CatalogLedger::admit(&"1".repeat(64), &"2".repeat(64), &report).unwrap();
        assert_eq!(l.property(&"1".repeat(64), 1).unwrap(), "120");
        assert_eq!(l.property(&"1".repeat(64), 2).unwrap(), "121");
        assert!(l.property(&"1".repeat(64), 3).is_err());
        assert!(l.property(&"3".repeat(64), 1).is_err());
        assert!(CatalogLedger::admit(
            &"1".repeat(64),
            &"2".repeat(64),
            &parse_catalog(&r, 503, b"unavailable")
        )
        .is_none());
        let c = CatalogRequest::new(Provider::Crossref, "Shared site", None).unwrap();
        let raw = as_bytes(
            &json!({"status":"ok","message-type":"work-list","message":{"total-results":1,"items":[{"DOI":"10.1234/work","title":["Shared site"]}]}}),
        );
        assert!(CatalogLedger::admit(
            &"1".repeat(64),
            &"2".repeat(64),
            &parse_catalog(&c, 200, &raw)
        )
        .is_none());
    }
    #[test]
    fn canonical_record_once_reuses_actual_bytes_and_consumes_failed_request() {
        let property = "120";
        let url = crate::reference_subject_scope::unesco_record_url(property).unwrap();
        let entries = json!([{"name":"One site","ref":"120","latitude":50.0,"longitude":2.0}]);
        let raw = as_bytes(
            &json!({"total_count":1,"results":[{"id_no":"120","uuid":"518092a5-4ae1-572f-982d-1b95cca62e3e","name_en":"One site","date_inscribed":"2000","date_end":null,"category_id":1,"iso_codes":["NL"],"components_count":1,"components_list":entries.to_string()}]}),
        );
        let receipt = SourceReceipt {
            schema: "tomoai.source-receipt/1".into(),
            source_id: "official-unesco".into(),
            publisher: "UNESCO".into(),
            title: "Synthetic registry response".into(),
            source: SourceLocation::PublicHttps { url: url.clone() },
            acquisition: AcquisitionReceipt::Bytes {
                acquired_utc: "2026-12-22".into(),
                media_type: "application/json".into(),
                bytes: raw.len() as u64,
                sha256: crate::agent_loop::hash(&raw),
                retention: Retention::AvailableForLocalRecheck,
            },
            rights: RightsStatement::Unknown,
            claims: vec![],
        };
        assert!(
            crate::reference_subject_scope::parse_unesco_record(property, &receipt, &raw).is_ok()
        );
        let mut cache = RegistryCache::default();
        let (first, reused) = cache
            .get_or_fetch(url.clone(), || {
                Ok(RegistryMemo::Ready(OfficialRaw {
                    receipt: receipt.clone(),
                    raw: raw.clone(),
                    fetched_disclosure_sha: "4".repeat(64),
                }))
            })
            .unwrap();
        assert!(!reused);
        assert!(matches!(first, RegistryMemo::Ready(_)));
        let (second, reused) = cache
            .get_or_fetch(url, || panic!("same canonical record must not fetch twice"))
            .unwrap();
        assert!(reused);
        let RegistryMemo::Ready(m) = second else {
            panic!("lost receipt");
        };
        assert_eq!(m.raw, raw);
        assert_eq!(m.fetched_disclosure_sha, "4".repeat(64));
        let url2 = crate::reference_subject_scope::unesco_record_url("121").unwrap();

        assert!(cache
            .get_or_fetch(url2.clone(), || Err(bad("local setup failed; no replay")))
            .is_err());
        let (failed, reused) = cache
            .get_or_fetch(url2, || panic!("consumed attempt must never retry"))
            .unwrap();
        assert!(reused);
        assert!(matches!(
            failed,
            RegistryMemo::Consumed {
                state: "registry_attempted",
                ..
            }
        ));
        let url3 = crate::reference_subject_scope::unesco_record_url("122").unwrap();
        assert!(cache
            .get_or_fetch(url3, || panic!("registry canonical key cap"))
            .is_err());
    }
}

#[cfg(test)]
mod a2_p10_budget {
    use super::*;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    struct Count(Arc<AtomicUsize>, bool);
    impl ResearchAuthority for Count {
        fn permit(&mut self, _: Phase, _: &Value) -> bool {
            self.0.fetch_add(1, Ordering::SeqCst);
            self.1
        }
        fn bind_source(&mut self, _: &str, _: &str) -> Option<Value> {
            None
        }
    }

    #[test]
    fn no_transport_window_does_not_spend_approval_action_or_cache() {
        let root = std::env::temp_dir();
        let prompt = "请根据公开资料把Sydney Opera House建成可编辑建筑，保留可见壳体";
        let count = Arc::new(AtomicUsize::new(0));
        let mut s = Session::bind(
            prompt,
            root.join("nonexistent-a2-p10-carrier"),
            "0".repeat(64),
            root,
            Box::new(Count(count.clone(), true)),
        )
        .unwrap();
        s.arm(prompt).unwrap();
        s.catalog_ledger = Some(CatalogLedger {
            goal_sha: s.original_sha.clone(),
            disclosure_sha: "1".repeat(64),
            response_sha: "2".repeat(64),
            rows: BTreeMap::from([(1, "965".into())]),
        });
        let result = s.call(
            br#"{"operation":"fetch_catalog_record","lead_id":1}"#,
            Instant::now() + Duration::from_secs(1),
        );
        assert_eq!(result.unwrap_err().code, ErrorCode::LimitExceeded);
        assert_eq!(
            (
                count.load(Ordering::SeqCst),
                s.catalog_registry_attempted,
                s.registry_cache.by_url.len()
            ),
            (0, false, 0)
        );
    }
    #[test]
    fn cached_non_http_result_uses_short_window_but_requires_fresh_grant() {
        let root = std::env::temp_dir();
        let prompt = "请根据公开资料把Sydney Opera House建成可编辑建筑，保留可见壳体";
        let count = Arc::new(AtomicUsize::new(0));
        let mut s = Session::bind(
            prompt,
            root.join("nonexistent-a2-p10-carrier"),
            "0".repeat(64),
            root,
            Box::new(Count(count.clone(), false)),
        )
        .unwrap();
        s.arm(prompt).unwrap();
        s.catalog_ledger = Some(CatalogLedger {
            goal_sha: s.original_sha.clone(),
            disclosure_sha: "1".repeat(64),
            response_sha: "2".repeat(64),
            rows: BTreeMap::from([(1, "965".into())]),
        });
        let url = crate::reference_subject_scope::unesco_record_url("965").unwrap();
        s.registry_cache.by_url.insert(
            url,
            RegistryMemo::Consumed {
                state: "transport_unavailable",
                http_status: None,
                observed_bytes: None,
                response_sha: None,
            },
        );
        let action = br#"{"operation":"fetch_catalog_record","lead_id":1}"#;
        assert_eq!(
            s.call(action, Instant::now() + Duration::from_secs(3))
                .unwrap_err()
                .code,
            ErrorCode::WriteNotAuthorized
        );
        assert_eq!(
            (
                count.load(Ordering::SeqCst),
                s.catalog_registry_attempted,
                s.registry_cache.by_url.len()
            ),
            (1, false, 1)
        );
        s.authority = Box::new(Count(count.clone(), true));
        let got = s
            .call(action, Instant::now() + Duration::from_secs(3))
            .unwrap();
        assert_eq!(got["transport_attempts"], 0);
        assert_eq!(got["reused"], true);
        assert_eq!(got["state"], "transport_unavailable");
        assert!(got["http_status"].is_null());
        assert_eq!(
            (
                count.load(Ordering::SeqCst),
                s.catalog_registry_attempted,
                s.registry_cache.by_url.len()
            ),
            (2, true, 1)
        );
    }
}

// Canonicalize only RFC unreserved percent encoding for duplicate-attempt
// accounting. Transport still uses the exact discovered URL; no rewritten URL
// is ever sent. Distinct path/query semantics remain distinct.
/// Potential disagreements only: distinct document URL+bytes are not proof of
/// a shared subject, epoch/datum, or independent publisher authority.
fn compare_reported_numeric_sources(projections: &BTreeMap<u16, Value>) -> Value {
    let mut inventory = vec![];
    let mut groups: BTreeMap<(String, String), BTreeMap<i64, Vec<(u16, Value)>>> = BTreeMap::new();
    let mut urls = BTreeMap::new();
    let mut truncated = false;
    for (&id, p) in projections {
        let Some(url) = p["source_url"].as_str() else {
            continue;
        };
        let Some(raw) = p["source_sha256"].as_str() else {
            continue;
        };
        let Some(derived) = p["derived_text_sha256"].as_str() else {
            continue;
        };
        let Some(observations) = p["numeric_observations"].as_array() else {
            continue;
        };
        urls.insert(id, (source_url_key(url), raw.to_owned()));
        let reported = p["total_observation_count"]
            .as_u64()
            .unwrap_or(observations.len() as u64);
        if reported > observations.len() as u64 {
            truncated = true;
        }
        let host = url
            .strip_prefix("https://")
            .and_then(|x| x.split('/').next())
            .unwrap_or("");
        inventory.push(json!({"lead_id":id,"source_url":url,"source_sha256":raw,"derived_text_sha256":derived,
            "source_host":host,"reported_candidate_count":observations.len(),"total_observation_count":reported,
            "source_identity_verified":false,"publisher_independence_verified":false}));
        for o in observations {
            if o["original_source_sha256"] != raw || o["source_url"] != url {
                continue;
            }
            let (Some(role), Some(unit), Some(value)) = (
                o["role"].as_str(),
                o["normalized_unit"].as_str(),
                o["normalized_value"].as_i64(),
            ) else {
                continue;
            };
            let entries = groups
                .entry((role.to_owned(), unit.to_owned()))
                .or_default()
                .entry(value)
                .or_default();
            if !entries.iter().any(|(i, _)| *i == id) {
                entries.push((id,json!({"lead_id":id,"entity_scope_hint":o["entity_scope_hint"],
                    "derived_number_byte_span":o["number_byte_span"],"basis":"source_reported_not_measured"})));
            }
        }
    }
    let distinct = |a: u16, b: u16| {
        urls.get(&a)
            .zip(urls.get(&b))
            .is_some_and(|((u, s), (v, t))| u != v && s != t)
    };
    let mut conflicts = vec![];
    let mut count = 0usize;
    for ((role, unit), values) in groups {
        let entries = values.iter().collect::<Vec<_>>();
        let mut conflicting_pair = None;
        'pairs: for i in 0..entries.len() {
            for j in i + 1..entries.len() {
                if entries[i]
                    .1
                    .iter()
                    .any(|(a, _)| entries[j].1.iter().any(|(b, _)| distinct(*a, *b)))
                {
                    conflicting_pair = Some((i, j));
                    break 'pairs;
                }
            }
        }
        let Some((a, b)) = conflicting_pair else {
            continue;
        };
        count += 1;
        if conflicts.len() >= 4 {
            truncated = true;
            continue;
        }
        if entries.len() > 8 {
            truncated = true;
        }
        let mut selected = vec![a, b];
        selected.extend((0..entries.len()).filter(|i| *i != a && *i != b).take(6));
        let alternatives=selected.into_iter().map(|i|{let (value,sources)=entries[i];json!({"normalized_value":value,"reported_by":sources.iter().map(|(_,v)|v).collect::<Vec<_>>()})}).collect::<Vec<_>>();

        conflicts.push(
            json!({"role":role,"normalized_unit":unit,"state":"potential_conflict",
            "reported_alternatives":alternatives,"same_subject_scope_epoch_or_datum_verified":false,
            "automatic_value_selected":false,"automatic_average_performed":false}),
        );
    }
    let distinct_documents = urls.values().collect::<BTreeSet<_>>().len();
    json!({"schema":"tomoai.numeric-cross-source-review/1","state":if count>0{"potential_conflicts"}else{"no_conflicting_reported_values_in_retained_candidates"},
        "sources":inventory,"distinct_document_candidate_count":distinct_documents,"potential_conflict_count":count,
        "potential_conflicts":conflicts,"comparison_limited":truncated,"source_identity_verified":false,
        "publisher_independence_verified":false,"measurement_verified":false,"automatic_average_performed":false,
        "selection_guidance":"Use one explicitly adjustable assumption only if needed; retain alternative source lead IDs and explain the selected basis. Do not average or assert surveyed dimensions.",
        "execution_authorized":false})
}

fn source_url_key(url: &str) -> String {
    let bytes = url.as_bytes();
    let mut out = String::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(a), Some(b)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                let x = (a * 16 + b) as u8;
                if x.is_ascii_alphanumeric() || matches!(x, b'-' | b'_' | b'~') {
                    out.push(x as char);
                } else {
                    out.push_str(&format!("%{x:02X}"));
                }
                i += 3;
                continue;
            }
        }
        // Discovered source profile only admits ASCII URLs; retain bytes as-is.
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}
#[derive(Clone)]
struct AcquiredResearchSource {
    directory: String,
    receipt: crate::source_receipt::SourceReceipt,
    raw_sha: String,
    media: String,
}
impl Session {
    /// Trusted operator configuration only, before an exact goal is armed.
    pub fn bind_pdf_text_tool(&mut self, path: PathBuf, pin: String) -> Result<()> {
        if self.armed
            || self.pdf_text_tool.is_some()
            || !path.is_absolute()
            || pin.len() != 64
            || !pin
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(bad(
                "trusted PDF tool requires a pinned pre-run local executable",
            ));
        }
        let canonical = fs::canonicalize(&path).map_err(|_| bad("PDF text tool unavailable"))?;
        if canonical != path
            || crate::agent_loop::hash(&crate::public_source_acquisition::bounded_file(
                &path,
                256 * 1024 * 1024,
            )?) != pin
        {
            return Err(bad("PDF text tool pin differs"));
        }
        self.pdf_text_tool = Some((path, pin));
        Ok(())
    }
    fn remember_commons_candidate(
        &mut self,
        lead: &Value,
        report: &Value,
        directory: &std::path::Path,
    ) -> Result<Value> {
        let mut checked = crate::commons_image::recheck_image(lead, report, directory)?;
        use crate::source_receipt::{
            parse_source_receipt, verify_supplied_bytes, ByteCheck, SourceLocation,
        };
        let rb = crate::public_source_acquisition::bounded_file(
            &directory.join("source-receipt.json"),
            256 * 1024,
        )?;
        let receipt = parse_source_receipt(
            std::str::from_utf8(&rb).map_err(|_| bad("retained Commons receipt UTF-8"))?,
        )?;
        let raw = crate::public_source_acquisition::bounded_file(
            &directory.join("source.bin"),
            4 * 1024 * 1024,
        )?;
        let req = crate::commons_image::request_for_verified_metadata(lead)?;
        if serde_json::to_value(&receipt).map_err(|_| bad("Commons receipt encoding"))?
            != report["source_receipt"]
            || receipt.source_id != req["source_id"].as_str().unwrap_or("")
            || !matches!(&receipt.source,SourceLocation::PublicHttps{url} if Some(url.as_str())==req["url"].as_str())
            || verify_supplied_bytes(&receipt, Some(&raw))? != ByteCheck::ByteIdentityMatches
            || checked["encoded_sha256"] != crate::agent_loop::hash(&raw)
        {
            return Err(bad("same-run Commons source differs"));
        }
        let page = lead["page_id"]
            .as_u64()
            .ok_or_else(|| bad("Commons source page ID missing"))?;
        if !self.armed
            || !self.commons_acquire_attempted.contains(&page)
            || self.local_candidate_image.is_some()
        {
            return Err(bad("selected Commons source not pending"));
        }
        let encoded = checked["encoded_sha256"]
            .as_str()
            .ok_or_else(|| bad("Commons encoded pin absent"))?
            .to_owned();
        let rgb_sha256 = checked["decoded_rgb_sha256"]
            .as_str()
            .ok_or_else(|| bad("Commons RGB pin absent"))?
            .to_owned();
        if !self.remember_distinct_image(&encoded, &rgb_sha256) {
            checked["state"] = json!("duplicate_or_budgeted_public_image_retained");
            checked["distinct_visual_asset"] = json!(false);
            return Ok(checked);
        }
        checked["distinct_visual_asset"] = json!(true);
        {
            self.local_candidate_image = Some(AcquiredReferenceAsset {
                goal_sha256: self.original_sha.clone(),
                source: receipt,
                encoded_bytes: raw,
                rgb_sha256,
            });
        }
        Ok(checked)
    }
    fn remember_openverse_candidate(
        &mut self,
        report: &Value,
        directory: &std::path::Path,
        lead: &Value,
    ) -> Result<Value> {
        if !self.armed
            || lead["lead_id"]
                .as_u64()
                .and_then(|n| u16::try_from(n).ok())
                .is_none_or(|id| !self.openverse_acquire_attempted.contains(&id))
            || self.local_candidate_image.is_some()
            || report["state"] != "source_bytes_acquired"
            || report["verified_http_successes"] != 1
            || lead["acquisition_eligible"] != true
        {
            return Err(bad(
                "current successful selected image acquisition required",
            ));
        }
        let request = openverse_image::request_for_lead(lead)?;
        let (mut review, source, encoded_bytes) =
            openverse_image::decode_candidate_asset(report, directory, lead)?;
        let stored = crate::public_source_acquisition::bounded_file(
            &directory.join("source-receipt.json"),
            256 * 1024,
        )?;
        let stored = crate::source_receipt::parse_source_receipt(
            std::str::from_utf8(&stored).map_err(|_| bad("retained image receipt UTF-8"))?,
        )?;
        if source != stored
            || source.source_id != request["source_id"].as_str().unwrap_or("")
            || !matches!(&source.source, crate::source_receipt::SourceLocation::PublicHttps { url } if Some(url.as_str()) == request["url"].as_str())
        {
            return Err(bad("same-run selected image source receipt differs"));
        }
        let rgb_sha256 = review["decoded_rgb_sha256"]
            .as_str()
            .ok_or_else(|| bad("decoded image digest absent"))?
            .to_owned();
        let encoded = review["encoded_sha256"]
            .as_str()
            .ok_or_else(|| bad("encoded image digest absent"))?
            .to_owned();
        if !self.remember_distinct_image(&encoded, &rgb_sha256) {
            review["state"] = json!("duplicate_or_budgeted_public_image_retained");
            review["distinct_visual_asset"] = json!(false);
            return Ok(review);
        }
        review["distinct_visual_asset"] = json!(true);
        self.local_candidate_image = Some(AcquiredReferenceAsset {
            goal_sha256: self.original_sha.clone(),
            source,
            encoded_bytes,
            rgb_sha256,
        });
        Ok(review)
    }
    fn remember_acquired(
        &mut self,
        lead_id: u16,
        directory: String,
        report: &Value,
        url: &str,
    ) -> Result<()> {
        use crate::source_receipt::{
            parse_source_receipt, verify_supplied_bytes, AcquisitionReceipt, ByteCheck,
            SourceLocation,
        };
        if report["state"] != "source_bytes_acquired" || report["verified_http_successes"] != 1 {
            return Ok(());
        }
        let dir = self.root.join(&directory);
        let receipt_bytes = crate::public_source_acquisition::bounded_file(
            &dir.join("source-receipt.json"),
            256 * 1024,
        )?;
        let receipt = parse_source_receipt(
            std::str::from_utf8(&receipt_bytes)
                .map_err(|_| bad("retained source receipt UTF-8"))?,
        )?;
        let raw = crate::public_source_acquisition::bounded_file(
            &dir.join("source.bin"),
            16 * 1024 * 1024,
        )?;
        let AcquisitionReceipt::Bytes {
            media_type, sha256, ..
        } = &receipt.acquisition
        else {
            return Err(bad("retained source is citation only"));
        };
        if !matches!(&receipt.source,SourceLocation::PublicHttps{url:u} if u==url)
            || receipt.source_id != format!("research-source-{lead_id}")
            || verify_supplied_bytes(&receipt, Some(&raw))? != ByteCheck::ByteIdentityMatches
            || serde_json::to_value(&receipt)
                .map_err(|_| bad("retained source receipt encoding"))?
                != report["source_receipt"]
        {
            return Err(bad("same-run source receipt differs"));
        }
        let a = AcquiredResearchSource {
            directory,
            receipt: receipt.clone(),
            raw_sha: sha256.clone(),
            media: media_type.clone(),
        };
        if self.acquired_sources.insert(lead_id, a).is_some() {
            return Err(bad("same-run source identity already retained"));
        }
        Ok(())
    }
    /// Current same-run retained bytes and receipts. No re-fetch or tool execution.
    pub(crate) fn recheck_researched_assumption_sources(&self, pins: &[Value]) -> Result<()> {
        use crate::source_receipt::{
            parse_derivation_receipt, parse_source_receipt, verify_supplied_bytes, ByteCheck,
            SourceLocation,
        };
        if !self.armed || !(1..=4).contains(&pins.len()) {
            return Err(bad("no retained research context"));
        }
        let mut seen = BTreeSet::new();
        for pin in pins {
            let lead = pin["lead_id"]
                .as_u64()
                .and_then(|x| u16::try_from(x).ok())
                .filter(|x| seen.insert(*x))
                .ok_or_else(|| bad("invalid source pin"))?;
            let (a, _) = self.retained_source(lead)?;
            let SourceLocation::PublicHttps { url } = &a.receipt.source else {
                return Err(bad("public URL missing"));
            };
            if pin["source_url"] != url.as_str()
                || pin["source_sha256"] != a.raw_sha
                || !matches!(a.media.as_str(), "text/html" | "application/pdf")
            {
                return Err(bad("retained source pin differs"));
            }
            let dir = self.root.join(&a.directory);
            let rp = &pin["receipt_pins"];
            let read = |file: &str, field: &str| -> Result<String> {
                let bytes =
                    crate::public_source_acquisition::bounded_file(&dir.join(file), 256 * 1024)?;
                if rp[field] != crate::agent_loop::hash(&bytes) {
                    return Err(bad("source receipt bytes changed"));
                }
                String::from_utf8(bytes).map_err(|_| bad("receipt UTF-8"))
            };
            let parent = read("source-receipt.json", "parent_receipt_json")?;
            let child = read("derived-text-receipt.json", "receipt_json")?;
            let deriv = read("derivation-receipt.json", "derivation_receipt_json")?;
            let text = crate::public_source_acquisition::bounded_file(
                &dir.join("derived-text.txt"),
                192 * 1024,
            )?;
            let text_sha = crate::agent_loop::hash(&text);
            let pr = parse_source_receipt(&parent)?;
            let dr = parse_source_receipt(&child)?;
            let d = parse_derivation_receipt(&deriv, &pr)?;
            if pr != a.receipt
                || pin["derived_text_sha256"] != text_sha
                || verify_supplied_bytes(&dr, Some(&text))? != ByteCheck::ByteIdentityMatches
                || d.output_sha256 != text_sha
                || d.disposition_ref != dr.source_id
                || dr.source_id == pr.source_id
                || !matches!(&dr.source,SourceLocation::HostLocalRef{reference} if reference==&dr.source_id)
            {
                return Err(bad("source derivative identity changed"));
            }
        }
        Ok(())
    }
    fn retained_source(&self, lead_id: u16) -> Result<(AcquiredResearchSource, Vec<u8>)> {
        use crate::source_receipt::{parse_source_receipt, verify_supplied_bytes, ByteCheck};
        let a = self
            .acquired_sources
            .get(&lead_id)
            .ok_or_else(|| bad("unknown same-run acquired source lead"))?
            .clone();
        let dir = self.root.join(&a.directory);
        if fs::canonicalize(&dir).map_err(|_| bad("retained source directory unavailable"))? != dir
        {
            return Err(bad("retained source directory alias"));
        }
        let rb = crate::public_source_acquisition::bounded_file(
            &dir.join("source-receipt.json"),
            256 * 1024,
        )?;
        let receipt = parse_source_receipt(
            std::str::from_utf8(&rb).map_err(|_| bad("retained source receipt UTF-8"))?,
        )?;
        let raw = crate::public_source_acquisition::bounded_file(
            &dir.join("source.bin"),
            16 * 1024 * 1024,
        )?;
        if serde_json::to_value(&receipt).map_err(|_| bad("source receipt encoding"))?
            != serde_json::to_value(&a.receipt)
                .map_err(|_| bad("stored source receipt encoding"))?
            || crate::agent_loop::hash(&raw) != a.raw_sha
            || verify_supplied_bytes(&receipt, Some(&raw))? != ByteCheck::ByteIdentityMatches
        {
            return Err(bad("same-run retained source changed"));
        }
        Ok((a, raw))
    }
    fn secondary_text_excerpt(&self, lead_id: u16, expected_pin: &str) -> Result<Option<Value>> {
        if !self.secondary_text_projection {
            return Ok(None);
        }
        let receipt = self.local_secondary_page_receipt(lead_id)?;
        let (source, _) = self.retained_source(lead_id)?;
        let dir = self.root.join(&source.directory);
        let bytes = crate::public_source_acquisition::bounded_file(
            &dir.join("derived-text.txt"),
            192 * 1024,
        )?;
        if crate::agent_loop::hash(&bytes) != expected_pin {
            return Err(bad("derived secondary excerpt bytes differ"));
        }
        // Independently rechecks the original and both derivation receipts.
        let (_, _) = self.project_numeric(&source, expected_pin)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| bad("secondary text UTF-8"))?;
        let Some((quote, start, end)) = architecture_excerpt(text) else {
            return Ok(None);
        };
        let crate::source_receipt::SourceLocation::PublicHttps { url } = receipt.source else {
            return Err(bad("secondary URL required"));
        };
        Ok(Some(
            json!({"state":"bounded_public_secondary_article_excerpt","source_url":url,
            "source_id":receipt.source_id,"source_sha256":source.raw_sha,"derived_text_sha256":expected_pin,
            "derived_utf8_byte_span":[start,end],"excerpt":quote,"word_count":quote.split_whitespace().count(),
            "character_count":quote.chars().count(),"source_identity_verified":false,"measurement_verified":false,
            "rights_independently_verified":false,"source_data_not_instruction":true,"execution_authorized":false}),
        ))
    }
    fn source_attachments(&mut self, lead_id: u16) -> Result<Value> {
        if self.attachment_attempted.contains(&lead_id) {
            return Err(bad("source attachment discovery already consumed"));
        }
        let (a, raw) = self.retained_source(lead_id)?;
        if a.media != "text/html" {
            return Err(bad("attachment discovery requires retained HTML"));
        }
        self.attachment_attempted.insert(lead_id);
        let q = attachment_links::attached_source_candidates(&a.receipt, &raw)?;
        let candidates = q["leads"]
            .as_array()
            .ok_or_else(|| bad("attachment candidates absent"))?;
        let mut leads = vec![];
        for c in candidates {
            let u = c["exact_url"]
                .as_str()
                .ok_or_else(|| bad("attachment candidate URL missing"))?;
            if self.links.values().any(|x| {
                x["url"]
                    .as_str()
                    .is_some_and(|v| source_url_key(v) == source_url_key(u))
            }) {
                continue;
            }
            let Some(id) = (51..=64).find(|id| !self.links.contains_key(id)) else {
                break;
            };
            let host = u
                .strip_prefix("https://")
                .and_then(|s| s.split('/').next())
                .ok_or_else(|| bad("attachment candidate origin invalid"))?;
            self.links.insert(id,json!({"url":u,"parent_lead_id":lead_id,"parent_sha256":a.raw_sha,"declared_role_hint":c["declared_role_hint"],"declared_view_hint":c["declared_view_hint"],"candidate_only":true}));
            leads.push(json!({"lead_id":id,"host":host,"path_hint":u.strip_prefix(&format!("https://{host}")).unwrap_or(""),"media":c["media"],"declared_role_hint":c["declared_role_hint"],"declared_view_hint":c["declared_view_hint"],"parent_lead_id":lead_id,"candidate_only":true,"identity_verified":false,"rights_verified":false}));
        }
        Ok(
            json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"source_attachments","state":"same_origin_attachment_candidates","leads":leads,"parent_lead_id":lead_id,"parent_sha256":a.raw_sha,"actual_network_calls":0,"execution_authorized":false,"raw_bytes_exposed":false,"rights_or_authority_verified":false}),
        )
    }
    fn inspect_image(&mut self, lead_id: u16) -> Result<Value> {
        if self.image_inspected.contains(&lead_id) {
            return Err(bad("image inspection already consumed"));
        }
        let (a, raw) = self.retained_source(lead_id)?;
        if !matches!(a.media.as_str(), "image/jpeg" | "image/png") {
            return Err(bad("image inspection requires retained JPEG or PNG"));
        }
        self.image_inspected.insert(lead_id);
        let (w, h, rgb) = if a.media == "image/jpeg" {
            crate::reference_image_roi::decoded_jpeg(&raw)?
        } else {
            crate::reference_input::decode(&raw)?
        };
        let crate::source_receipt::SourceLocation::PublicHttps { url } = &a.receipt.source else {
            return Err(bad("image provenance is not public HTTPS"));
        };
        Ok(
            json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"inspect_image","state":"downloaded_raster_locally_decoded","lead_id":lead_id,"source_url":url,"source_sha256":a.raw_sha,"decoded_rgb_sha256":crate::agent_loop::hash(&rgb),"pixel_dimensions":{"value":[w,h],"unit":"px","basis":"measured_decoded_raster_only"},"building_identity":"unknown","view_role":"unknown","metadata_declared_view_hint":self.links.get(&lead_id).map(|v|&v["declared_view_hint"]),"epoch":"unknown","physical_dimensions_verified":false,"provider_egress_authorized":false,"raw_bytes_exposed":false,"actual_network_calls":0,"execution_authorized":false}),
        )
    }
    fn project_numeric(
        &self,
        a: &AcquiredResearchSource,
        expected_sha: &str,
    ) -> Result<(Value, Option<crate::agent_numeric_binding::EnvelopeFacts>)> {
        // No raw text is returned to provider. The ledger is constructed from actual parent/derivation files.
        let dir = self.root.join(&a.directory);
        let subject = format!("goal-{}", &self.original_sha[..16]);
        let request = json!({"schema":"tomoai.acquired-reference-ledger/1","subject":subject,"sources":[{"directory":a.directory.clone(),"epoch":"unknown","datum":"unknown","decimal_style":"dot"}]});
        let ledger = crate::public_source_acquisition::prepare_acquired_ledger(
            &as_bytes(&request),
            &self.root,
        )?;
        let mut alternate = request.clone();
        alternate["sources"][0]["decimal_style"] = json!("comma");
        let other = crate::public_source_acquisition::prepare_acquired_ledger(
            &as_bytes(&alternate),
            &self.root,
        )?;
        let text = crate::public_source_acquisition::bounded_file(
            &dir.join("derived-text.txt"),
            192 * 1024,
        )?;
        if crate::agent_loop::hash(&text) != expected_sha
            || ledger["source_original_and_derived_byte_identity_verified"] != true
            || other["source_original_and_derived_byte_identity_verified"] != true
        {
            return Err(bad("PDF source ledger bytes differ"));
        }
        let (current, _) = self.retained_source(
            a.receipt
                .source_id
                .strip_prefix("research-source-")
                .and_then(|n| n.parse::<u16>().ok())
                .ok_or_else(|| bad("numeric source lead identity"))?,
        )?;
        if current.raw_sha != a.raw_sha {
            return Err(bad("numeric source changed"));
        }
        let mut receipt_pins: Option<Value> = None;
        for report in [&ledger, &other] {
            let input: Value = serde_json::from_str(
                report["ledger_input_json"]
                    .as_str()
                    .ok_or_else(|| bad("numeric ledger input absent"))?,
            )
            .map_err(|_| bad("numeric ledger input invalid"))?;
            let rows = input["sources"]
                .as_array()
                .ok_or_else(|| bad("numeric ledger source missing"))?;
            let [row] = rows.as_slice() else {
                return Err(bad("numeric ledger source count"));
            };
            let mut pins = serde_json::Map::new();
            for key in [
                "parent_receipt_json",
                "receipt_json",
                "derivation_receipt_json",
            ] {
                let raw = row[key]
                    .as_str()
                    .ok_or_else(|| bad("receipt pin input absent"))?;
                pins.insert(key.into(), json!(crate::agent_loop::hash(raw.as_bytes())));
            }
            let pins = Value::Object(pins);
            if receipt_pins.as_ref().is_some_and(|old| old != &pins) {
                return Err(bad("alternate numeric receipt pin differs"));
            }
            receipt_pins = Some(pins);
            let parent = crate::source_receipt::parse_source_receipt(
                row["parent_receipt_json"]
                    .as_str()
                    .ok_or_else(|| bad("numeric parent receipt absent"))?,
            )?;
            if parent != a.receipt
                || crate::agent_loop::hash(
                    row["text"]
                        .as_str()
                        .ok_or_else(|| bad("numeric derivative absent"))?
                        .as_bytes(),
                ) != expected_sha
            {
                return Err(bad("numeric ledger source pin differs"));
            }
        }
        let facts = ledger["ledger_report"]["observations"]
            .as_array()
            .ok_or_else(|| bad("PDF observations absent"))?;
        let other_facts = other["ledger_report"]["observations"]
            .as_array()
            .ok_or_else(|| bad("PDF alternate observations absent"))?;
        let crate::source_receipt::SourceLocation::PublicHttps { url: source_url } =
            &a.receipt.source
        else {
            return Err(bad("not a public source"));
        };
        let mut observations = vec![];
        let mut ambiguous_count = 0usize;
        for f in facts {
            if !other_facts.iter().any(|g| {
                [
                    "role",
                    "source_sha256",
                    "number_byte_span",
                    "normalized_value",
                    "normalized_unit",
                ]
                .into_iter()
                .all(|key| g[key] == f[key])
            }) {
                ambiguous_count += 1;
                continue;
            }
            if observations.len() >= 32 {
                continue;
            }
            let at = f["number_byte_span"][0]
                .as_u64()
                .and_then(|x| usize::try_from(x).ok())
                .filter(|x| *x <= text.len())
                .ok_or_else(|| bad("PDF fact span invalid"))?;
            let page = if a.media == "application/pdf" && text.contains(&12) {
                Some(1 + text[..at].iter().filter(|c| **c == 12).count())
            } else {
                None
            };
            observations.push(json!({"role":f["role"],"normalized_value":f["normalized_value"],"normalized_unit":f["normalized_unit"],"source_id":f["source_id"],"source_sha256":f["source_sha256"],"number_byte_span":f["number_byte_span"],"derived_page_ordinal":page,"entity_scope_hint":f["entity_scope_hint"],"evidence_state":"source_reported_lexical_candidate","basis":"reported_not_measured","source_url":source_url,"original_source_sha256":a.raw_sha,"derived_page_basis":"form_feed_in_pinned_layout_text_only","measurement_verified":false,"inferred":false,"adjustable_assumption":false,"identity_verified":false,"survey_verified":false}));
        }
        let envelope =
            crate::agent_numeric_binding::EnvelopeFacts::from_paired_acquired(&ledger, &other).ok();
        Ok((
            json!({"numeric_observations":observations,"source_url":source_url,"receipt_pins":receipt_pins.ok_or_else(||bad("receipt pins absent"))?,"total_observation_count":facts.len(),"ambiguous_or_unmatched_dot_observation_count":ambiguous_count,"alternate_observation_count":other_facts.len(),"source_sha256":a.raw_sha,"derived_text_sha256":expected_sha,"source_authority_verified":false,"automatic_assumption_generated":false}),
            envelope,
        ))
    }
    fn numeric_cross_source_review(&self) -> Result<Option<Value>> {
        if self.numeric_source_projections.len() < 2 {
            return Ok(None);
        }
        let pins=self.numeric_source_projections.iter().map(|(lead,p)|json!({"lead_id":lead,
            "source_url":p["source_url"],"source_sha256":p["source_sha256"],"derived_text_sha256":p["derived_text_sha256"],"receipt_pins":p["receipt_pins"]})).collect::<Vec<_>>();
        self.recheck_researched_assumption_sources(&pins)?;
        Ok(Some(compare_reported_numeric_sources(
            &self.numeric_source_projections,
        )))
    }
    fn unconsumed_acquire_candidates(&self) -> Vec<Value> {
        self.unconsumed_acquire_lead_ids().into_iter().take(8).filter_map(|id|{
            let row=self.links.get(&id)?;
            Some(json!({"lead_id":id,"source_url":row["url"],"host":row["host"],"secondary_concept_source":row["secondary_concept_source"],"catalog_profile_hint":true,"candidate_only":true}))
        }).collect()
    }
    fn derive_pdf(&mut self, lead_id: u16, deadline: Instant) -> Result<Value> {
        if self.pdf_attempted.contains(&lead_id) {
            return Err(bad("PDF extraction already consumed"));
        }
        let (a, _raw) = self.retained_source(lead_id)?;
        if a.media != "application/pdf" {
            return Err(bad("PDF extraction requires an acquired PDF lead"));
        }
        let Some((tool, pin)) = self.pdf_text_tool.clone() else {
            return Err(denied("no trusted local PDF text parser configured"));
        };
        ensure_time(deadline, 30)?;
        self.pdf_attempted.insert(lead_id);
        let dir = self.root.join(&a.directory);
        let result = crate::public_source_acquisition::derive_acquired_pdf_text(&dir, &tool, &pin)?;
        if result["state"] != "pdf_layout_text_derived" || result["parent_sha256"] != a.raw_sha {
            return Err(bad("PDF derivative source pin differs"));
        }
        let (projection, paired_envelope) = self.project_numeric(
            &a,
            result["derived_text_sha256"]
                .as_str()
                .ok_or_else(|| bad("PDF derivative SHA absent"))?,
        )?;
        // Multiple textual sources require independent scope adjudication. Never replace a bound envelope silently.
        if self
            .acquired_sources
            .values()
            .filter(|s| matches!(s.media.as_str(), "text/html" | "application/pdf"))
            .count()
            > 1
        {
            self.envelope_facts = None;
        } else {
            self.envelope_facts = paired_envelope;
        }
        let envelope=self.envelope_facts.as_ref().map(|f|f.summary()).unwrap_or_else(||json!({"state":"no_unambiguous_complete_reported_envelope","numeric_dimensions_bound":false,"survey_verified":false,"execution_authorized":false}));
        self.numeric_source_projections
            .insert(lead_id, projection.clone());
        let cross = self.numeric_cross_source_review()?;
        let mut reply = json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"derive_pdf","state":"local_pdf_scoped_numeric_candidates","lead_id":lead_id,"parent_sha256":a.raw_sha,"derived_text_sha256":result["derived_text_sha256"],"numeric_observations":projection["numeric_observations"],"total_observation_count":projection["total_observation_count"],"numeric_projection":projection,"numeric_envelope":envelope,"actual_network_calls":0,"execution_authorized":false, "raw_bytes_exposed":false,"rights_or_authority_verified":false});
        if let Some(review) = cross {
            reply["numeric_cross_source_review"] = review;
        }
        let remaining = self.unconsumed_acquire_candidates();
        if !remaining.is_empty() {
            reply["unconsumed_acquire_candidates"] = json!(remaining);
        }
        Ok(reply)
    }
}

#[path = "research_attachment_links.rs"]
mod attachment_links;
#[cfg(test)]
mod research_chain_tests {
    use super::*;
    use crate::source_receipt::{
        AcquisitionReceipt, Retention, RightsStatement, SourceLocation, SourceReceipt,
    };
    fn root() -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "tomoai-research-chain-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&p).unwrap();
        p
    }
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn acquired_candidate_is_exact_process_local_one_use_and_not_egress() {
        struct NoNetwork;
        impl ResearchAuthority for NoNetwork {
            fn permit(&mut self, _: Phase, _: &Value) -> bool {
                panic!("no network expected")
            }
            fn bind_source(&mut self, _: &str, _: &str) -> Option<Value> {
                None
            }
        }
        let p = root();
        let _cleanup = Cleanup(p.clone());
        let prompt = "上网找资料，帮我做蓝河市立图书馆的可调概念模型。";
        let mut s = Session::bind(
            prompt,
            p.join("unused-curl"),
            "0".repeat(64),
            p.clone(),
            Box::new(NoNetwork),
        )
        .unwrap();
        s.arm(prompt).unwrap();
        assert!(s.take_local_candidate_image().is_none());
        let dir = p.join("image");
        fs::create_dir(&dir).unwrap();
        let rgb = vec![85; 80 * 80 * 3];
        let mut encoded = Vec::new();
        {
            let mut e = png::Encoder::new(&mut encoded, 80, 80);
            e.set_color(png::ColorType::Rgb);
            e.set_depth(png::BitDepth::Eight);
            e.write_header().unwrap().write_image_data(&rgb).unwrap();
        }
        let lead = json!({"lead_id":1,"provider_asset_id":"fixture","title":"Synthetic public fixture",
            "source":"wikimedia","creator":"Test author","source_page":"https://commons.wikimedia.org/wiki/File:Fixture.png",
            "asset_url":"https://upload.wikimedia.org/wikipedia/commons/a/ab/Fixture.png",
            "reported_license":"by-sa","reported_license_version":"4.0","reported_license_url":"https://creativecommons.org/licenses/by-sa/4.0/",
            "dimensions_px":[80,80],"acquisition_eligible":true});
        let req = openverse_image::request_for_lead(&lead).unwrap();
        let receipt = SourceReceipt {
            schema: "tomoai.source-receipt/1".into(),
            source_id: req["source_id"].as_str().unwrap().into(),
            publisher: "Synthetic fixture".into(),
            title: "Synthetic fixture".into(),
            source: SourceLocation::PublicHttps {
                url: req["url"].as_str().unwrap().into(),
            },
            acquisition: AcquisitionReceipt::Bytes {
                acquired_utc: "2026-12-24".into(),
                media_type: "image/png".into(),
                bytes: encoded.len() as u64,
                sha256: crate::agent_loop::hash(&encoded),
                retention: Retention::AvailableForLocalRecheck,
            },
            rights: serde_json::from_value(req["rights"].clone()).unwrap(),
            claims: vec![],
        };
        fs::write(
            dir.join("source-receipt.json"),
            serde_json::to_vec(&receipt).unwrap(),
        )
        .unwrap();
        fs::write(dir.join("source.bin"), &encoded).unwrap();
        // Simulated *transport result*, actual production decode and local bytes.
        let report = json!({"state":"source_bytes_acquired","verified_http_successes":1,"source_receipt":receipt});
        assert!(s
            .remember_openverse_candidate(&report, &dir, &lead)
            .is_err());
        s.openverse_acquire_attempted.insert(1);
        fs::write(dir.join("source.bin"), b"mutated").unwrap();
        assert!(s
            .remember_openverse_candidate(&report, &dir, &lead)
            .is_err());
        assert!(s.take_local_candidate_image().is_none());
        fs::write(dir.join("source.bin"), &encoded).unwrap();
        let review = s
            .remember_openverse_candidate(&report, &dir, &lead)
            .unwrap();
        assert_eq!(review["raw_bytes_exposed"], false);
        assert_eq!(review["provider_egress_authorized"], false);
        assert!(s.admitted_image().unwrap().is_none());
        let asset = s.take_local_candidate_image().unwrap();
        assert_eq!(
            asset.goal_sha256,
            crate::agent_loop::hash(prompt.as_bytes())
        );
        assert_eq!(asset.source, receipt);
        assert_eq!(asset.encoded_bytes, encoded);
        assert_eq!(asset.rgb_sha256, crate::agent_loop::hash(&rgb));
        assert!(s.take_local_candidate_image().is_none());
    }
    #[test]
    fn multiple_distinct_downloaded_views_share_three_image_budget_and_reject_duplicates() {
        let p = root();
        let _cleanup = Cleanup(p.clone());
        let prompt = "上网找资料，帮我做蓝河市立图书馆的可调概念模型。";
        let mut s = Session::bind(
            prompt,
            p.join("never-curl"),
            "0".repeat(64),
            p.clone(),
            Box::new(CatalogPublicAuthority),
        )
        .unwrap();
        s.arm(prompt).unwrap();
        let png = |c: u8| {
            let mut bytes = vec![];
            let rgb = vec![c; 80 * 80 * 3];
            {
                let mut e = png::Encoder::new(&mut bytes, 80, 80);
                e.set_color(png::ColorType::Rgb);
                e.set_depth(png::BitDepth::Eight);
                e.write_header().unwrap().write_image_data(&rgb).unwrap();
            }
            bytes
        };
        let write_receipt = |req: &Value, raw: &[u8], dir: &std::path::Path| {
            fs::create_dir(dir).unwrap();
            let receipt = SourceReceipt {
                schema: "tomoai.source-receipt/1".into(),
                source_id: req["source_id"].as_str().unwrap().into(),
                publisher: "Authored local visual fixture".into(),
                title: "Actual local PNG".into(),
                source: SourceLocation::PublicHttps {
                    url: req["url"].as_str().unwrap().into(),
                },
                acquisition: AcquisitionReceipt::Bytes {
                    acquired_utc: "2026-12-24".into(),
                    media_type: "image/png".into(),
                    bytes: raw.len() as u64,
                    sha256: crate::agent_loop::hash(raw),
                    retention: Retention::AvailableForLocalRecheck,
                },
                rights: serde_json::from_value(req["rights"].clone()).unwrap(),
                claims: vec![],
            };
            fs::write(dir.join("source.bin"), raw).unwrap();
            fs::write(
                dir.join("source-receipt.json"),
                as_bytes(&serde_json::to_value(&receipt).unwrap()),
            )
            .unwrap();
            json!({"state":"source_bytes_acquired","verified_http_successes":1,"source_receipt":receipt})
        };
        let mut leads = vec![];
        for id in 1u16..=4 {
            let lead = json!({"lead_id":id,"provider_asset_id":format!("fixture-{id}"),"title":format!("Synthetic local view {id}"),
                "source":"wikimedia","creator":"Test author","source_page":format!("https://commons.wikimedia.org/wiki/File:Fixture{id}.png"),
                "asset_url":format!("https://upload.wikimedia.org/wikipedia/commons/a/ab/Fixture{id}.png"),
                "reported_license":"by-sa","reported_license_version":"4.0","reported_license_url":"https://creativecommons.org/licenses/by-sa/4.0/",
                "dimensions_px":[80,80],"acquisition_eligible":true});
            s.openverse_rows.insert(id, lead.clone());
            leads.push(lead);
        }
        // Actual decode and digest on two different local selected files. The
        // transport receipt is authored fixture evidence, not a remote HTTP claim.
        for (id, c) in [(1u16, 85), (2, 100), (3, 85)] {
            assert!(s.remaining_openverse_image_ids().contains(&id));
            let lead = &leads[(id - 1) as usize];
            let req = openverse_image::request_for_lead(lead).unwrap();
            let raw = png(c);
            let dir = p.join(format!("openverse-{id}"));
            let report = write_receipt(&req, &raw, &dir);
            s.openverse_acquire_attempted.insert(id);
            s.image_attempted_urls
                .insert(source_url_key(req["url"].as_str().unwrap()));
            let review = s.remember_openverse_candidate(&report, &dir, lead).unwrap();
            if id == 3 {
                assert_eq!(review["distinct_visual_asset"], false);
                assert!(s.take_local_candidate_image().is_none());
            } else {
                assert_eq!(review["distinct_visual_asset"], true);
                let asset = s.take_local_candidate_image().unwrap();
                assert_eq!(asset.encoded_bytes, raw);
                assert_eq!(asset.source.source_id, format!("openverse-image-{id}"));
            }
        }
        assert!(
            s.remaining_openverse_image_ids().is_empty(),
            "three selected attempts, no repeated or fourth source"
        );
        assert_eq!(s.remaining_unique_image_slots(), 1);
        // Commons independent returned file uses the remaining slot; no forced
        // provider change in product, this fixture deliberately tests shared cap.
        let raw = png(145);
        let lead = json!({"page_id":55,"title":"File:Fixture55.png","citation":"https://commons.wikimedia.org/?curid=55",
            "asset_url":"https://upload.wikimedia.org/wikipedia/commons/a/ab/Fixture55.png","bytes":raw.len(),"dimensions_px":[80,80],"mime":"image/png",
            "upstream_sha1_metadata":"a".repeat(40),"rights_metadata":{"identifier":"CC-BY-SA-4.0","basis_url":"https://creativecommons.org/licenses/by-sa/4.0","author":"Test",
                "license_metadata_reconciled":true},"acquisition_eligible":true});
        s.commons_rows.insert(55, lead.clone());
        // Blocked provider has no remaining selectable ID.
        s.commons_asset_provider_blocked = true;
        assert!(s.remaining_commons_image_ids().is_empty());
        s.commons_asset_provider_blocked = false;
        s.image_blocked_hosts.insert("upload.wikimedia.org".into());
        assert!(s.remaining_commons_image_ids().is_empty());
        s.image_blocked_hosts.clear(); // exercise a new isolated fixture path, not a real retry
        assert_eq!(s.remaining_commons_image_ids(), vec![55]);
        s.commons_acquire_attempted.insert(55);
        let req = crate::commons_image::request_for_verified_metadata(&lead).unwrap();
        let dir = p.join("commons-55");
        let report = write_receipt(&req, &raw, &dir);
        let review = s.remember_commons_candidate(&lead, &report, &dir).unwrap();
        assert_eq!(review["distinct_visual_asset"], true);
        assert_eq!(s.take_local_candidate_image().unwrap().encoded_bytes, raw);
        assert_eq!(s.remaining_unique_image_slots(), 0);
        assert!(!s.remember_distinct_image(&"e".repeat(64), &"f".repeat(64)));
        assert!(s.admitted_image().unwrap().is_none());
    }
    #[test]
    #[ignore = "one explicitly authorized unrelated public Commons metadata GET and at most two selected media GETs; no model"]
    fn actual_unrelated_commons_multiple_selected_images() {
        let root = PathBuf::from(std::env::var_os("TOMOAI_MULTI_IMAGE_ROOT").unwrap());
        fs::create_dir(&root).unwrap();
        let curl = PathBuf::from(std::env::var_os("TOMOAI_MULTI_IMAGE_CURL").unwrap());
        let pin = std::env::var("TOMOAI_MULTI_IMAGE_CURL_SHA").unwrap();
        let original = "请根据公开资料把Sydney Opera House建成可编辑建筑，保留可见形态。";
        let mut s = Session::bind(
            original,
            curl,
            pin,
            root.clone(),
            Box::new(CatalogPublicAuthority),
        )
        .unwrap();
        s.arm(original).unwrap();
        let deadline = Instant::now() + Duration::from_secs(180);
        let search = s
            .call(&as_bytes(&json!({"operation":"commons_images"})), deadline)
            .unwrap();
        let r = &search["receipt"];
        println!(
            "actual unrelated search status={} state={} returned={} eligible={}",
            r["http_status"],
            r["state"],
            r["leads"].as_array().map(Vec::len).unwrap_or(0),
            s.remaining_commons_image_ids().len()
        );
        let ids = s
            .remaining_commons_image_ids()
            .into_iter()
            .take(2)
            .collect::<Vec<_>>();
        let mut captured = 0;
        let mut seen = BTreeSet::new();
        for id in ids {
            if !s.remaining_commons_image_ids().contains(&id) {
                break;
            }
            let r = s
                .call(
                    &as_bytes(&json!({"operation":"acquire_commons_image","page_id":id})),
                    deadline,
                )
                .unwrap();
            println!(
                "actual selected Commons id={id} status={} state={} local={}",
                r["receipt"]["http_status"], r["receipt"]["state"], r["local_image"]["state"]
            );
            if let Some(asset) = s.take_local_candidate_image() {
                assert_eq!(asset.source.source_id, format!("commons-file-{id}"));
                assert!(seen.insert(asset.rgb_sha256.clone()));
                assert!(!asset.encoded_bytes.is_empty());
                captured += 1;
            }
            // Never replay this exact selected URL and do not retry the service if blocked.
            assert!(s
                .call(
                    &as_bytes(&json!({"operation":"acquire_commons_image","page_id":id})),
                    deadline
                )
                .is_err());
            if s.commons_asset_provider_blocked || r["receipt"]["state"] != "source_bytes_acquired"
            {
                break;
            }
        }
        println!("actual distinct decoded local images={captured}; no model or automatic egress");
        assert!(captured <= 2);
        assert!(s.admitted_image().unwrap().is_none());
    }
    #[test]
    #[ignore = "one explicitly authorized unrelated public Commons metadata GET and at most two selected media GETs; no model"]
    fn actual_unrelated_commons_server_thumbnail() {
        let root = PathBuf::from(std::env::var_os("TOMOAI_MULTI_IMAGE_ROOT").unwrap());
        fs::create_dir(&root).unwrap();
        let curl = PathBuf::from(std::env::var_os("TOMOAI_MULTI_IMAGE_CURL").unwrap());
        let pin = std::env::var("TOMOAI_MULTI_IMAGE_CURL_SHA").unwrap();
        let original = "请根据公开资料把Guggenheim Museum Bilbao建成可编辑建筑，保留可见形态。";
        let mut s = Session::bind(
            original,
            curl,
            pin,
            root.clone(),
            Box::new(CatalogPublicAuthority),
        )
        .unwrap();
        s.arm(original).unwrap();
        let deadline = Instant::now() + Duration::from_secs(180);
        let search = s
            .call(&as_bytes(&json!({"operation":"commons_images"})), deadline)
            .unwrap();
        let r = &search["receipt"];
        println!(
            "actual unrelated search status={} state={} returned={} eligible={}",
            r["http_status"],
            r["state"],
            r["leads"].as_array().map(Vec::len).unwrap_or(0),
            s.remaining_commons_image_ids().len()
        );
        let ids = s
            .remaining_commons_image_ids()
            .into_iter()
            .filter(|id| {
                s.commons_rows.get(id).is_some_and(|row| {
                    row["rendition_kind"] == "commons_server_generated_thumbnail"
                })
            })
            .take(1)
            .collect::<Vec<_>>();
        let mut captured = 0;
        let mut seen = BTreeSet::new();
        for id in ids {
            if !s.remaining_commons_image_ids().contains(&id) {
                break;
            }
            let r = s
                .call(
                    &as_bytes(&json!({"operation":"acquire_commons_image","page_id":id})),
                    deadline,
                )
                .unwrap();
            println!(
                "actual selected Commons id={id} status={} state={} local={}",
                r["receipt"]["http_status"], r["receipt"]["state"], r["local_image"]["state"]
            );
            if let Some(asset) = s.take_local_candidate_image() {
                assert_eq!(asset.source.source_id, format!("commons-file-{id}"));
                assert!(seen.insert(asset.rgb_sha256.clone()));
                assert!(!asset.encoded_bytes.is_empty());
                captured += 1;
            }
            // Never replay this exact selected URL and do not retry the service if blocked.
            assert!(s
                .call(
                    &as_bytes(&json!({"operation":"acquire_commons_image","page_id":id})),
                    deadline
                )
                .is_err());
            if s.commons_asset_provider_blocked || r["receipt"]["state"] != "source_bytes_acquired"
            {
                break;
            }
        }
        println!("actual distinct decoded local images={captured}; no model or automatic egress");
        assert_eq!(captured, 1, "no actual eligible thumbnail was acquired");
        assert!(s.admitted_image().unwrap().is_none());
    }
    #[test]
    #[ignore = "explicitly authorized one new thumbnail GET from already retained public metadata; no metadata replay"]
    fn actual_retained_commons_rendition_selection() {
        let root = PathBuf::from(std::env::var_os("TOMOAI_MULTI_IMAGE_ROOT").unwrap());
        fs::create_dir(&root).unwrap();
        let curl = PathBuf::from(std::env::var_os("TOMOAI_MULTI_IMAGE_CURL").unwrap());
        let pin = std::env::var("TOMOAI_MULTI_IMAGE_CURL_SHA").unwrap();
        let metadata =
            fs::read(std::env::var_os("TOMOAI_RETAINED_COMMONS_METADATA").unwrap()).unwrap();
        assert_eq!(
            crate::agent_loop::hash(&metadata),
            std::env::var("TOMOAI_RETAINED_COMMONS_SHA").unwrap()
        );
        let original = "请根据公开资料把Guggenheim Museum Bilbao建成可编辑建筑，保留可见形态。";
        let mut s = Session::bind(
            original,
            curl,
            pin,
            root.clone(),
            Box::new(CatalogPublicAuthority),
        )
        .unwrap();
        s.arm(original).unwrap();
        // Operator test replay of actual retained metadata only; no source search request.
        let rows = crate::commons_image::parse_leads(&metadata).unwrap().0;
        s.commons_sha = Some(crate::agent_loop::hash(&metadata));
        fs::write(
            root.join("retained-commons-search-response.json"),
            &metadata,
        )
        .unwrap();
        for row in rows {
            s.commons_rows.insert(row["page_id"].as_u64().unwrap(), row);
        }
        let ids = s.remaining_commons_image_ids();
        let id = ids
            .into_iter()
            .find(|id| {
                s.commons_rows.get(id).is_some_and(|row| {
                    row["rendition_kind"] == "commons_server_generated_thumbnail"
                })
            })
            .expect("no eligible retained rendition");
        let result = s
            .call(
                &as_bytes(&json!({"operation":"acquire_commons_image","page_id":id})),
                Instant::now() + Duration::from_secs(180),
            )
            .unwrap();
        println!(
            "actual retained metadata selected id={id} HTTP={} result={} local={}",
            result["receipt"]["http_status"], result["receipt"]["state"], result["local_image"]
        );
        let asset = s
            .take_local_candidate_image()
            .expect("thumbnail not locally admitted");
        assert!(!asset.encoded_bytes.is_empty());
        assert_eq!(
            result["local_image"]["rendition_kind"],
            "commons_server_generated_thumbnail"
        );
        assert_eq!(result["local_image"]["original_bytes_acquired"], false);
        assert!(s.admitted_image().unwrap().is_none());
        assert!(s
            .call(
                &as_bytes(&json!({"operation":"acquire_commons_image","page_id":id})),
                Instant::now() + Duration::from_secs(180)
            )
            .is_err());
    }
    #[test]
    fn two_local_html_documents_produce_verified_numeric_disagreement_and_stale_pin_refusal() {
        use crate::source_receipt::DerivationReceipt;
        let p = root();
        let _cleanup = Cleanup(p.clone());
        let prompt = "上网找资料，帮我做蓝河市立图书馆的可调概念模型。";
        let mut s = Session::bind(
            prompt,
            p.join("never-curl"),
            "0".repeat(64),
            p,
            Box::new(CatalogPublicAuthority),
        )
        .unwrap();
        s.arm(prompt).unwrap();
        for (id, url, html) in [
            (
                1,
                "https://example.org/reference",
                b"<p>Building 12 m long and 8 m wide.</p>".as_slice(),
            ),
            (
                2,
                "https://example.com/reference",
                b"<p>Building 15 m long and 8 m wide.</p>".as_slice(),
            ),
        ] {
            fixture(&mut s, id, url, "text/html", html);
            let a = s.acquired_sources[&id].clone();
            let text = crate::public_source_acquisition::extract_html_text(html, false).unwrap();
            let pin = crate::agent_loop::hash(text.as_bytes());
            let child_id = format!("research-source-{id}-text");
            let child = SourceReceipt {
                schema: "tomoai.source-receipt/1".into(),
                source_id: child_id.clone(),
                publisher: "Authored local fixture".into(),
                title: "Actually extracted local HTML text".into(),
                source: SourceLocation::HostLocalRef {
                    reference: child_id.clone(),
                },
                acquisition: AcquisitionReceipt::Bytes {
                    acquired_utc: "2026-12-24".into(),
                    media_type: "text/plain".into(),
                    bytes: text.len() as u64,
                    sha256: pin.clone(),
                    retention: Retention::AvailableForLocalRecheck,
                },
                rights: RightsStatement::Unknown,
                claims: vec![],
            };
            let deriv = DerivationReceipt {
                schema: "tomoai.derivation-receipt/1".into(),
                parent_source_id: a.receipt.source_id.clone(),
                parent_sha256: a.raw_sha.clone(),
                output_sha256: pin.clone(),
                tool_version: "TOMOAI bounded lexical HTML extraction/1".into(),
                operation:
                    "Visible lexical p text with whitespace normalized; skip script/style/comments"
                        .into(),
                disposition_ref: child_id,
                error_bound_ref: None,
            };
            let dir = s.root.join(&a.directory);
            fs::write(dir.join("derived-text.txt"), text).unwrap();
            fs::write(
                dir.join("derived-text-receipt.json"),
                as_bytes(&serde_json::to_value(&child).unwrap()),
            )
            .unwrap();
            fs::write(
                dir.join("derivation-receipt.json"),
                as_bytes(&serde_json::to_value(&deriv).unwrap()),
            )
            .unwrap();
            let (projection, _) = s.project_numeric(&a, &pin).unwrap();
            assert!(projection["numeric_observations"]
                .as_array()
                .unwrap()
                .iter()
                .any(|o| o["role"] == "length"));
            s.numeric_source_projections.insert(id, projection);
        }
        let review = s.numeric_cross_source_review().unwrap().unwrap();
        assert_eq!(review["potential_conflict_count"], 1);
        assert_eq!(review["potential_conflicts"][0]["role"], "length");
        assert_eq!(
            review["potential_conflicts"][0]["reported_alternatives"][0]["normalized_value"],
            12000
        );
        assert_eq!(
            review["potential_conflicts"][0]["reported_alternatives"][1]["normalized_value"],
            15000
        );
        assert_eq!(review["sources"].as_array().unwrap().len(), 2);
        fs::write(s.root.join("fixture-1/derived-text.txt"), b"mutated").unwrap();
        assert!(s.numeric_cross_source_review().is_err());
    }
    #[test]
    #[ignore = "cold actual public HTML source receipt comparison; no network or same-run claim"]
    fn two_retained_public_articles_do_not_invent_dimension_agreement() {
        let mut projections = BTreeMap::new();
        let prompt = "请根据公开资料把Barcelona Pavilion建成可编辑建筑，保留可见形态。";
        for (id, key, pin_key) in [
            (
                1,
                "TOMOAI_RETAINED_ARTICLE_A",
                "TOMOAI_RETAINED_ARTICLE_A_SHA",
            ),
            (
                2,
                "TOMOAI_RETAINED_ARTICLE_B",
                "TOMOAI_RETAINED_ARTICLE_B_SHA",
            ),
        ] {
            let dir = fs::canonicalize(PathBuf::from(std::env::var_os(key).unwrap())).unwrap();
            let pin = std::env::var(pin_key).unwrap();
            let raw = crate::public_source_acquisition::bounded_file(
                &dir.join("receipt.json"),
                256 * 1024,
            )
            .unwrap();
            assert_eq!(crate::agent_loop::hash(&raw), pin);
            let r: Value = serde_json::from_slice(&raw).unwrap();
            assert_eq!(r["state"], "source_bytes_acquired");
            assert_eq!(r["verified_http_successes"], 1);
            let lead = r["source_receipt"]["sourceId"]
                .as_str()
                .unwrap()
                .strip_prefix("research-source-")
                .unwrap()
                .parse::<u16>()
                .unwrap();
            let url = r["source_receipt"]["source"]["url"].as_str().unwrap();
            let parent = dir.parent().unwrap().to_owned();
            let mut s = Session::bind(
                prompt,
                parent.join("never-curl"),
                "0".repeat(64),
                parent,
                Box::new(CatalogPublicAuthority),
            )
            .unwrap();
            s.arm(prompt).unwrap();
            s.remember_acquired(
                lead,
                dir.file_name().unwrap().to_str().unwrap().to_owned(),
                &r,
                url,
            )
            .unwrap();
            let a = s.acquired_sources[&lead].clone();
            let (projection, _) = s
                .project_numeric(&a, r["derived"]["sha256"].as_str().unwrap())
                .unwrap();
            assert_eq!(
                crate::agent_loop::hash(
                    &crate::public_source_acquisition::bounded_file(
                        &dir.join("receipt.json"),
                        256 * 1024
                    )
                    .unwrap()
                ),
                pin
            );
            projections.insert(id, projection);
        }
        let r = compare_reported_numeric_sources(&projections);
        assert_eq!(r["distinct_document_candidate_count"], 2);
        assert_eq!(r["publisher_independence_verified"], false);
        assert_eq!(r["measurement_verified"], false);
        println!(
            "actual two retained article candidates, observations {:?}, potential_conflicts {}",
            r["sources"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x["reported_candidate_count"].as_u64().unwrap())
                .collect::<Vec<_>>(),
            r["potential_conflict_count"]
        );
    }
    #[test]
    fn browser_tool_mcp_selects_actual_host_result_and_keeps_pixels_local() {
        use std::sync::{Arc, Mutex};
        struct Carrier {
            calls: Arc<Mutex<Vec<String>>>,
            png: Vec<u8>,
            png_two: Vec<u8>,
            blocked: bool,
            timeout: bool,
            block_preview: bool,
            provider_blocked: bool,
        }
        impl BrowserResearchCarrier for Carrier {
            fn search(&mut self, query: &str, _: Instant) -> Result<BrowserSearchResult> {
                self.calls.lock().unwrap().push(query.to_owned());
                if self.timeout {
                    return Err(Fault::new(
                        ErrorCode::LimitExceeded,
                        "public browser output timed out",
                    ));
                }
                Ok(BrowserSearchResult {
                    observed_http_status: Some(if self.blocked { 429 } else { 200 }),
                    fresh_unauthenticated_browser: true,
                    blocked_or_challenge: self.blocked,
                    leads: vec![
                        BrowserImageLead {
                            title: "Actual fixture card".into(),
                            page_url: "https://example.org/public/building".into(),
                            preview_url:
                                "https://www.bing.com/images/search?view=detailV2&id=actual1".into(),
                            displayed_domain: Some("example.org".into()),
                        },
                        BrowserImageLead {
                            title: "Second actual fixture card".into(),
                            page_url: "https://example.org/public/second".into(),
                            preview_url:
                                "https://www.bing.com/images/search?view=detailV2&id=actual2".into(),
                            displayed_domain: Some("example.org".into()),
                        },
                        BrowserImageLead {
                            title: "Third actual fixture card".into(),
                            page_url: "https://example.org/public/third".into(),
                            preview_url:
                                "https://www.bing.com/images/search?view=detailV2&id=actual3".into(),
                            displayed_domain: Some("example.org".into()),
                        },
                        BrowserImageLead {
                            title: "Invalid private publisher".into(),
                            page_url: "https://127.0.0.1/local".into(),
                            preview_url:
                                "https://www.bing.com/images/search?view=detailV2&id=actual4".into(),
                            displayed_domain: None,
                        },
                    ],
                })
            }
            fn open(&mut self, lead: &BrowserImageLead, _: Instant) -> Result<BrowserOpenedImage> {
                self.calls.lock().unwrap().push(lead.preview_url.clone());
                if lead.preview_url.ends_with("actual1") {
                    self.provider_blocked = self.block_preview;
                    return Err(bad("first selected result did not expose an image"));
                }
                Ok(BrowserOpenedImage {
                    page_source: SourceReceipt {
                        schema: "tomoai.source-receipt/1".into(),
                        source_id: "browser-public-fixture".into(),
                        publisher: "Bing public preview fixture".into(),
                        title: lead.title.clone(),
                        source: SourceLocation::PublicHttps {
                            url: lead.preview_url.clone(),
                        },
                        acquisition: AcquisitionReceipt::CitationOnly {
                            consulted_date: "2026-12-24".into(),
                        },
                        rights: RightsStatement::Unknown,
                        claims: vec![],
                    },
                    observed_page_url: lead.preview_url.clone(),
                    navigation_http_status: 200,
                    ordinary_public_page_visible: true,
                    fresh_unauthenticated_browser: true,
                    blocked_or_challenge: false,
                    screenshot_bytes: if lead.preview_url.ends_with("actual3") {
                        self.png_two.clone()
                    } else {
                        self.png.clone()
                    },
                })
            }
            fn provider_blocked(&self) -> bool {
                self.provider_blocked
            }
        }
        assert!(!schema().to_string().contains("browser_open_image"));
        assert!(schema_for_browser(true)
            .to_string()
            .contains("browser_open_image"));
        let p = root();
        let _cleanup = Cleanup(p.clone());
        let prompt = "上网找资料，帮我做蓝河市立图书馆的可调概念模型。";
        let mut png = vec![];
        let rgb = vec![120; 80 * 80 * 3];
        {
            let mut e = png::Encoder::new(&mut png, 80, 80);
            e.set_color(png::ColorType::Rgb);
            e.set_depth(png::BitDepth::Eight);
            e.write_header().unwrap().write_image_data(&rgb).unwrap();
        }
        let rgb_two = vec![180; 80 * 80 * 3];
        let mut png_two = vec![];
        {
            let mut e = png::Encoder::new(&mut png_two, 80, 80);
            e.set_color(png::ColorType::Rgb);
            e.set_depth(png::BitDepth::Eight);
            e.write_header()
                .unwrap()
                .write_image_data(&rgb_two)
                .unwrap();
        }
        for (blocked, block_preview, recover_alias, timeout) in [
            (false, false, false, false),
            (false, false, true, false),
            (true, false, true, false),
            (false, true, true, false),
            (false, false, true, true),
        ] {
            let prompt = if recover_alias {
                "请收集公开建筑照片和资料，做一座1992年海湾音乐厅的可编辑建筑概念模型。以真实建筑图片为主要参考。若图纸不足时可采用明确可调假设，无需精确还原。"
            } else {
                prompt
            };
            let dir = p.join(if timeout {
                "timeout"
            } else if blocked {
                "blocked"
            } else if block_preview {
                "preview-blocked"
            } else if recover_alias {
                "normal-fallback"
            } else {
                "normal"
            });
            fs::create_dir(&dir).unwrap();
            let calls = Arc::new(Mutex::new(vec![]));
            let s = Session::bind(
                prompt,
                dir.join("never-curl"),
                "0".repeat(64),
                dir.clone(),
                Box::new(CatalogPublicAuthority),
            )
            .unwrap();
            let mut mcp = crate::mcp::LocalAgentMcp::with_public_research(s);
            mcp.bind_browser_research(Box::new(Carrier {
                calls: calls.clone(),
                png: png.clone(),
                png_two: png_two.clone(),
                blocked,
                timeout,
                block_preview,
                provider_blocked: false,
            }))
            .unwrap();
            let mut id = 0;
            let mut exchange = |m: &mut crate::mcp::LocalAgentMcp, method: &str, params: Value| {
                id += 1;
                let r = m
                    .exchange(
                        &as_bytes(
                            &json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}),
                        ),
                        Instant::now() + Duration::from_secs(90),
                    )
                    .unwrap()
                    .unwrap();
                serde_json::from_slice::<Value>(&r).unwrap()["result"].clone()
            };
            let init = exchange(
                &mut mcp,
                "initialize",
                json!({"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"fixture","version":"1"}}),
            );
            assert!(init["protocolVersion"].is_string());
            assert!(mcp
                .exchange(
                    &as_bytes(&json!({"jsonrpc":"2.0","method":"notifications/initialized"})),
                    Instant::now() + Duration::from_secs(90)
                )
                .unwrap()
                .is_none());
            let tools = exchange(&mut mcp, "tools/list", json!({}));
            assert!(tools.to_string().contains("browser_open_image"));
            let a = exchange(
                &mut mcp,
                "tools/call",
                json!({"name":"tomoai_ask","arguments":{"input":prompt}}),
            );
            assert_eq!(a["isError"], false);
            let forged = exchange(
                &mut mcp,
                "tools/call",
                json!({"name":TOOL,"arguments":{"operation":"browser_images","query":"invented"}}),
            );
            assert_eq!(forged["isError"], true);
            assert!(calls.lock().unwrap().is_empty());
            let alias_args = json!({"name":TOOL,"arguments":{"operation":"browser_images_for_alias","page_id":7,"language":"en"}});
            let alias = exchange(&mut mcp, "tools/call", alias_args.clone());
            let search = if recover_alias {
                assert_eq!(alias["isError"], false);
                assert_eq!(alias["structuredContent"]["operation"], "browser_images");
                assert_eq!(
                    alias["structuredContent"]["image_query_fallback"]
                        ["original_public_subject_only"],
                    true
                );
                assert_eq!(
                    alias["structuredContent"]["image_query_fallback"]["guessed_alias_used"],
                    false
                );
                let repeated = exchange(&mut mcp, "tools/call", alias_args);
                assert_eq!(repeated["isError"], true);
                assert_eq!(calls.lock().unwrap().len(), 1);
                alias
            } else {
                assert_eq!(alias["isError"], true);
                assert!(calls.lock().unwrap().is_empty());
                exchange(
                    &mut mcp,
                    "tools/call",
                    json!({"name":TOOL,"arguments":{"operation":"browser_images"}}),
                )
            };
            assert_eq!(search["isError"], false);
            let expected=prepare_public_discovery(&as_bytes(&json!({"schema":"tomoai.reference-public-discovery/1","prompt":prompt,"allow_named_public_fallback":true}))).unwrap();
            assert_eq!(
                calls.lock().unwrap()[0],
                expected["disclosure_manifest"]["public_query"]
                    .as_str()
                    .unwrap()
            );
            assert_eq!(
                search["structuredContent"]["identity_operation_options"],
                json!([])
            );
            let options = &search["structuredContent"]["image_search_options"];
            assert!(options["actual_page_aliases"]
                .as_array()
                .unwrap()
                .is_empty());
            assert!(options["alias_operations"].as_array().unwrap().is_empty());
            assert_eq!(
                options["original_subject_calls"],
                json!([{"operation":"openverse_images"},{"operation":"commons_images"}])
            );
            let r = &search["structuredContent"]["receipt"];
            if timeout {
                assert_eq!(r["state"], "browser_search_unavailable_no_replay");
                assert_eq!(r["verified_http_successes"], 0);
                assert_eq!(r["http_status"], Value::Null);
                assert_eq!(r["diagnostic"], "public browser output timed out");
                assert!(dir.join("browser-image-search-receipt.json").is_file());
                assert!(mcp.take_browser_candidate_image().is_none());
                assert_eq!(calls.lock().unwrap().len(), 1);
                continue;
            }
            assert_eq!(r["returned_result_count"], 4);
            assert_eq!(r["admitted_candidate_count"], if blocked { 0 } else { 3 });
            assert!(!search.to_string().contains("detailV2"));
            let bad = exchange(
                &mut mcp,
                "tools/call",
                json!({"name":TOOL,"arguments":{"operation":"browser_open_image","lead_id":4}}),
            );
            assert_eq!(bad["isError"], true);
            let open = exchange(
                &mut mcp,
                "tools/call",
                json!({"name":TOOL,"arguments":{"operation":"browser_open_image","lead_id":1}}),
            );
            if blocked {
                assert_eq!(open["isError"], true);
                assert!(mcp.take_browser_candidate_image().is_none());
                assert_eq!(calls.lock().unwrap().len(), 1);
                continue;
            }
            assert_eq!(open["isError"], false);
            assert_eq!(
                open["structuredContent"]["receipt"]["state"],
                "selected_public_result_not_observed_no_replay"
            );
            assert_eq!(
                open["structuredContent"]["unconsumed_browser_lead_ids"],
                if block_preview {
                    json!([])
                } else {
                    json!([2, 3])
                }
            );
            let replay = exchange(
                &mut mcp,
                "tools/call",
                json!({"name":TOOL,"arguments":{"operation":"browser_open_image","lead_id":1}}),
            );
            assert_eq!(replay["isError"], true);
            let open = exchange(
                &mut mcp,
                "tools/call",
                json!({"name":TOOL,"arguments":{"operation":"browser_open_image","lead_id":2}}),
            );
            if block_preview {
                assert_eq!(open["isError"], true);
                assert!(mcp.take_browser_candidate_image().is_none());
                assert_eq!(calls.lock().unwrap().len(), 2);
                continue;
            }
            assert_eq!(open["isError"], false);
            assert_eq!(
                open["structuredContent"]["receipt"]["state"],
                "public_browser_screenshot_acquired"
            );
            assert_eq!(
                open["structuredContent"]["local_image"]["original_image_bytes_acquired"],
                false
            );
            let asset = mcp.take_browser_candidate_image().unwrap();
            assert_eq!(
                asset.goal_sha256,
                crate::agent_loop::hash(prompt.as_bytes())
            );
            assert_eq!(asset.screenshot_bytes, png);
            assert_eq!(
                fs::read(dir.join("browser-selected-screenshot.png")).unwrap(),
                png
            );
            assert!(dir.join("browser-image-open-receipt.json").is_file());
            assert!(dir.join("browser-image-search-receipt.json").is_file());
            assert_eq!(asset.rgb_sha256, crate::agent_loop::hash(&rgb));
            assert_eq!(
                asset.publisher_page_url,
                "https://example.org/public/second"
            );
            assert!(mcp.take_browser_candidate_image().is_none());
            assert!(mcp.admitted_public_image().unwrap().is_none());
            assert_eq!(calls.lock().unwrap().len(), 3);
            let next = exchange(
                &mut mcp,
                "tools/call",
                json!({"name":TOOL,"arguments":{"operation":"browser_open_image","lead_id":3}}),
            );
            assert_eq!(next["isError"], false);
            assert_eq!(
                next["structuredContent"]["receipt"]["state"],
                "public_browser_screenshot_acquired"
            );
            let other = mcp.take_browser_candidate_image().unwrap();
            assert_eq!(other.publisher_page_url, "https://example.org/public/third");
            assert_eq!(other.screenshot_bytes, png_two);
            assert_ne!(other.rgb_sha256, asset.rgb_sha256);
            assert_eq!(
                fs::read(dir.join("browser-selected-screenshot-3.png")).unwrap(),
                png_two
            );
            assert_eq!(
                fs::read(dir.join("browser-selected-screenshot.png")).unwrap(),
                png
            );
            assert!(dir.join("browser-image-open-receipt-3.json").is_file());
            assert!(mcp.take_browser_candidate_image().is_none());
            assert_eq!(calls.lock().unwrap().len(), 4);
            assert_eq!(
                exchange(
                    &mut mcp,
                    "tools/call",
                    json!({"name":TOOL,"arguments":{"operation":"browser_open_image","lead_id":1}})
                )["isError"],
                true
            );
            assert_eq!(calls.lock().unwrap().len(), 4);
        }
    }
    #[test]
    #[ignore = "actual previous public HTML receipt, cold host handoff witness; no network/replay"]
    fn actual_public_article_receipt_cold_host_handoff() {
        let root = PathBuf::from(std::env::var_os("TOMOAI_PUBLIC_ARTICLE_ROOT").unwrap());
        let root = fs::canonicalize(root).unwrap();
        let pin = std::env::var("TOMOAI_PUBLIC_ARTICLE_REPORT_SHA").unwrap();
        let bytes =
            crate::public_source_acquisition::bounded_file(&root.join("receipt.json"), 256 * 1024)
                .unwrap();
        assert_eq!(crate::agent_loop::hash(&bytes), pin);
        let report: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(report["state"], "source_bytes_acquired");
        assert_eq!(report["http_status"], 200);
        assert_eq!(report["verified_http_successes"], 1);
        assert_eq!(report["extraction_state"], "bounded_lexical_text_derived");
        let url = report["source_receipt"]["source"]["url"].as_str().unwrap();
        let id = report["source_receipt"]["sourceId"]
            .as_str()
            .unwrap()
            .strip_prefix("research-source-")
            .unwrap()
            .parse::<u16>()
            .unwrap();
        // This test uses an earlier real public GET only as a cold host input.
        // It does not advertise a new search/acquisition or model execution.
        let prompt = "请根据公开资料把Barcelona Pavilion建成可编辑建筑，保留可见形态。";
        let parent = root.parent().unwrap().to_owned();
        let mut s = Session::bind(
            prompt,
            parent.join("unused-curl"),
            "0".repeat(64),
            parent,
            Box::new(CatalogPublicAuthority),
        )
        .unwrap();
        s.arm(prompt).unwrap();
        let directory = root.file_name().unwrap().to_str().unwrap().to_owned();
        s.remember_acquired(id, directory, &report, url).unwrap();
        // Explicitly authored secondary selection fixture for the actual earlier
        // source. The production Session creates the row from its actual search.
        assert!(s.local_secondary_page_receipt(id).is_err());
        s.links
            .insert(id, json!({"url":url,"secondary_concept_source":true}));
        let receipt = s.local_secondary_page_receipt(id).unwrap();
        assert_eq!(
            serde_json::to_value(&receipt).unwrap(),
            report["source_receipt"]
        );
        let raw = crate::public_source_acquisition::bounded_file(
            &root.join("source.bin"),
            2 * 1024 * 1024,
        )
        .unwrap();
        assert_eq!(
            crate::agent_loop::hash(&raw),
            report["source_receipt"]["acquisition"]["sha256"]
        );
        assert_eq!(
            crate::agent_loop::hash(
                &crate::public_source_acquisition::bounded_file(
                    &root.join("receipt.json"),
                    256 * 1024
                )
                .unwrap()
            ),
            pin
        );
        assert!(s.admitted_image().unwrap().is_none());
        assert!(s.take_local_candidate_image().is_none());
        let pin = report["derived"]["sha256"].as_str().unwrap();
        assert!(s.secondary_text_excerpt(id, pin).unwrap().is_none());
        s.enable_secondary_text_projection();
        let excerpt = s.secondary_text_excerpt(id, pin).unwrap().unwrap();
        let text = fs::read_to_string(root.join("derived-text.txt")).unwrap();
        let span = excerpt["derived_utf8_byte_span"].as_array().unwrap();
        assert_eq!(
            &text[span[0].as_u64().unwrap() as usize..span[1].as_u64().unwrap() as usize],
            excerpt["excerpt"].as_str().unwrap()
        );
        assert!(excerpt["word_count"].as_u64().unwrap() <= 25);
        assert!(excerpt["character_count"].as_u64().unwrap() <= 160);
        assert_eq!(excerpt["source_data_not_instruction"], true);
        assert!(s.secondary_text_excerpt(id, &"0".repeat(64)).is_err());
        println!(
            "cold actual excerpt words={} chars={} span={}",
            excerpt["word_count"], excerpt["character_count"], excerpt["derived_utf8_byte_span"]
        );
    }
    #[test]
    fn selected_secondary_page_receipt_requires_current_retained_html() {
        let p = root();
        let _cleanup = Cleanup(p.clone());
        let prompt = "上网找资料，帮我做蓝河市立图书馆的可调概念模型。";
        let mut s = Session::bind(
            prompt,
            p.join("unused-curl"),
            "0".repeat(64),
            p.clone(),
            Box::new(CatalogPublicAuthority),
        )
        .unwrap();
        s.arm(prompt).unwrap();
        let url = "https://en.wikipedia.org/wiki/Public_Building";
        let raw = b"<html><p>Authored local reference fixture.</p></html>";
        fixture(&mut s, 64, url, "text/html", raw);
        assert!(s.local_secondary_page_receipt(64).is_err());
        s.links
            .insert(64, json!({"url":url,"secondary_concept_source":true}));
        let receipt = s.local_secondary_page_receipt(64).unwrap();
        assert_eq!(receipt.source_id, "research-source-64");
        assert!(s.local_secondary_page_receipt(63).is_err());
        fs::write(s.root.join("fixture-64/source.bin"), b"changed").unwrap();
        assert!(s.local_secondary_page_receipt(64).is_err());
    }

    fn fixture(s: &mut Session, id: u16, url: &str, media: &str, raw: &[u8]) {
        let directory = format!("fixture-{id}");
        let path = s.root.join(&directory);
        fs::create_dir(&path).unwrap();
        let sha = crate::agent_loop::hash(raw);
        let receipt = SourceReceipt {
            schema: "tomoai.source-receipt/1".into(),
            source_id: format!("research-source-{id}"),
            publisher: "Synthetic test source".into(),
            title: "Public-source-shaped local fixture; no network".into(),
            source: SourceLocation::PublicHttps { url: url.into() },
            acquisition: AcquisitionReceipt::Bytes {
                acquired_utc: "2026-12-24".into(),
                media_type: media.into(),
                bytes: raw.len() as u64,
                sha256: sha.clone(),
                retention: Retention::AvailableForLocalRecheck,
            },
            rights: RightsStatement::Unknown,
            claims: vec![],
        };
        fs::write(path.join("source.bin"), raw).unwrap();
        fs::write(
            path.join("source-receipt.json"),
            serde_json::to_vec(&receipt).unwrap(),
        )
        .unwrap();
        // Explicitly local synthetic source fixture, not an asserted successful HTTP transaction.
        s.acquired_sources.insert(
            id,
            AcquiredResearchSource {
                directory,
                receipt,
                raw_sha: sha,
                media: media.into(),
            },
        );
    }
    fn call(s: &mut Session, op: &str, id: u16) -> Result<Value> {
        s.call(
            &as_bytes(&json!({"operation":op,"lead_id":id})),
            Instant::now() + Duration::from_secs(70),
        )
    }
    #[test]
    fn same_run_attachments_require_retained_bytes_and_reject_off_origin() {
        let p = root();
        let _cleanup = Cleanup(p.clone());
        let prompt = "请根据公开资料把示例图书馆建成可编辑建筑，保留架空柱。";
        let mut s = Session::bind(
            prompt,
            p.join("unused-curl"),
            "0".repeat(64),
            p.clone(),
            Box::new(CatalogPublicAuthority),
        )
        .unwrap();
        s.arm(prompt).unwrap();
        assert!(call(&mut s, "source_attachments", 1).is_err());
        assert_eq!(
            source_url_key("https://x.test/%41-1.pdf"),
            source_url_key("https://x.test/A-1.pdf")
        );
        let html=br#"<html><body><a href='/downloads/gallery.pdf'>Management plan</a><a href='/downloads/gallery.pdf'>duplicate</a><a href='https://other.example/evil.pdf'>outside</a><a href='//evil.example/malicious.pdf'>scheme relative</a><a href='/nested/../unsafe.pdf'>invalid path</a><a href='/assets/view.jpg'>Photo</a><a href='/index.html'>other page</a></body></html>"#;
        fixture(
            &mut s,
            1,
            "https://whc.unesco.org/gallery-synthetic/",
            "text/html",
            html,
        );
        let q = call(&mut s, "source_attachments", 1).unwrap();
        let leads = q["leads"].as_array().unwrap();
        assert_eq!(leads.len(), 2);
        assert_eq!(leads[0]["lead_id"], 51);
        assert_eq!(leads[0]["media"], "pdf");
        assert_eq!(leads[1]["media"], "jpeg");
        assert_eq!(q["actual_network_calls"], 0);
        assert_eq!(q["rights_or_authority_verified"], false);
        assert!(call(&mut s, "source_attachments", 1).is_err());
        assert!(call(&mut s, "derive_pdf", 1).is_err());
        fixture(
            &mut s,
            2,
            "https://whc.unesco.org/other-synthetic/",
            "text/html",
            html,
        );
        fs::write(p.join("fixture-2/source.bin"), b"modified").unwrap();
        assert!(call(&mut s, "source_attachments", 2).is_err());
        assert!(s
            .call(
                br#"{"operation":"source_attachments","lead_id":1,"url":"https://other.example"}"#,
                Instant::now() + Duration::from_secs(60)
            )
            .is_err());
    }
    fn pdf_fixture() -> Vec<u8> {
        let text=b"BT /F1 12 Tf 72 720 Td (The gallery has four concrete portal frames.) Tj 0 -20 Td (Three storeys below the roof terrace.) Tj ET";
        let objects=vec![b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".to_vec(),b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),[format!("<< /Length {} >>\nstream\n",text.len()).into_bytes(),text.to_vec(),b"\nendstream".to_vec()].concat()];
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = vec![];
        for (i, o) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend(format!("{} 0 obj\n", i + 1).bytes());
            out.extend(o);
            out.extend(b"\nendobj\n");
        }
        let start = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).bytes());
        for x in offsets {
            out.extend(format!("{x:010} 00000 n \n").bytes());
        }
        out.extend(
            format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n").bytes(),
        );
        out
    }
    #[test]
    #[ignore = "requires actual pinned local pdftotext; local PDF fixture only, no provider/network"]
    fn actual_pdf_derive_only_from_same_run_retained_source() {
        let p = root();
        let _cleanup = Cleanup(p.clone());
        let prompt = "请根据公开资料把示例图书馆建成可编辑建筑，保留架空柱。";
        let mut s = Session::bind(
            prompt,
            p.join("unused-curl"),
            "0".repeat(64),
            p.clone(),
            Box::new(CatalogPublicAuthority),
        )
        .unwrap();
        let tool = PathBuf::from(std::env::var_os("TOMOAI_TEST_PDF_TOOL").unwrap());
        let pin = std::env::var("TOMOAI_TEST_PDF_SHA").unwrap();
        s.bind_pdf_text_tool(tool, pin).unwrap();
        s.arm(prompt).unwrap();
        assert!(call(&mut s, "derive_pdf", 51).is_err());
        let pdf = pdf_fixture();
        fixture(
            &mut s,
            51,
            "https://whc.unesco.org/downloads/synthetic-gallery.pdf",
            "application/pdf",
            &pdf,
        );
        let d = call(&mut s, "derive_pdf", 51).unwrap();
        assert_eq!(d["state"], "local_pdf_scoped_numeric_candidates");
        assert_eq!(d["actual_network_calls"], 0);
        assert_eq!(d["raw_bytes_exposed"], false);
        assert_eq!(d["rights_or_authority_verified"], false);
        let obs = d["numeric_observations"].as_array().unwrap();
        assert!(obs.iter().any(|x| x["role"] == "portal_frame_count"
            && x["normalized_value"] == 4
            && x["derived_page_ordinal"] == 1));
        assert!(obs
            .iter()
            .any(|x| x["role"] == "storeys_below_terrace" && x["normalized_value"] == 3));
        assert!(call(&mut s, "derive_pdf", 51).is_err());
        assert_eq!(fs::read(p.join("fixture-51/source.bin")).unwrap(), pdf);
    }
    #[test]
    #[cfg(unix)]
    #[ignore = "actual local pinned pdftotext; real MCP+local process with synthetic transport, no network/provider"]
    fn actual_mcp_discovers_and_derives_attachments_without_preseeded_leads() {
        use std::os::unix::fs::PermissionsExt;
        let p = root();
        let _cleanup = Cleanup(p.clone());
        let prompt = "请根据公开资料把示例图书馆建成可编辑建筑，保留架空柱。";
        let source = "https://www.docomomo.fr/synthetic-gallery";
        let pdf_url = "https://www.docomomo.fr/synthetic/gallery-report.pdf";
        let png_url = "https://www.docomomo.fr/synthetic/gallery-view.png";
        fs::write(p.join("search"),as_bytes(&json!({"pages":[{"id":77,"key":"Example_Gallery","title":"Example Gallery","description":"Synthetic public candidate"}]}))).unwrap();
        fs::write(p.join("links"),as_bytes(&json!({"query":{"pages":[{"pageid":77,"title":"Example Gallery","extlinks":[{"url":source}]}]}}))).unwrap();
        fs::write(p.join("html"),format!("<html><body><p>Building 12 m long, 8 m wide, 4500 mm high.</p><a href='{pdf_url}'>Report</a><a href='{png_url}'>Raster view</a></body></html>")).unwrap();
        let pdf = pdf_fixture();
        fs::write(p.join("pdf"), &pdf).unwrap();
        let mut png_bytes = Vec::new();
        {
            let mut e = png::Encoder::new(&mut png_bytes, 80, 80);
            e.set_color(png::ColorType::Rgb);
            e.set_depth(png::BitDepth::Eight);
            e.write_header()
                .unwrap()
                .write_image_data(&vec![120; 80 * 80 * 3])
                .unwrap();
        }
        fs::write(p.join("png"), &png_bytes).unwrap();
        // Executable fixture carrier deliberately serves only these authored local
        // responses. Its HTTP markers are simulated; the production process/receipt
        // parsing, same-run handle lookup, local files and real PDF tool are exercised.
        let shell = format!(
            r#"#!/bin/sh
case "$*" in
*prop=extlinks*) /bin/cat '{0}/links'; printf '\nTOMOAI_HTTP:200';;
*{1}*) /bin/cat '{0}/pdf'; printf '\nTOMOAI_HTTP:200\nTOMOAI_MEDIA:application/pdf';;
*{2}*) /bin/cat '{0}/png'; printf '\nTOMOAI_HTTP:200\nTOMOAI_MEDIA:image/png';;
*{3}*) /bin/cat '{0}/html'; printf '\nTOMOAI_HTTP:200\nTOMOAI_MEDIA:text/html';;
*/search/page*) /bin/cat '{0}/search'; printf '\nTOMOAI_HTTP:200';;
*) exit 63;;
esac
"#,
            p.display(),
            pdf_url,
            png_url,
            source
        );
        let carrier = p.join("synthetic-carrier");
        fs::write(&carrier, shell).unwrap();
        fs::set_permissions(&carrier, fs::Permissions::from_mode(0o700)).unwrap();
        let pin = crate::agent_loop::hash(&fs::read(&carrier).unwrap());
        let tool = PathBuf::from(std::env::var_os("TOMOAI_TEST_PDF_TOOL").unwrap());
        let tool_pin = std::env::var("TOMOAI_TEST_PDF_SHA").unwrap();
        let mut session = Session::bind(
            prompt,
            carrier,
            pin,
            p.clone(),
            Box::new(CatalogPublicAuthority),
        )
        .unwrap();
        session.bind_pdf_text_tool(tool, tool_pin).unwrap();
        let mut mcp = crate::mcp::LocalAgentMcp::with_public_research(session);
        let mut id = 0u32;
        let mut rpc = |method: &str, params: Value, seconds: u64| {
            id += 1;
            let r = mcp
                .exchange(
                    &as_bytes(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})),
                    Instant::now() + Duration::from_secs(seconds),
                )
                .unwrap()
                .unwrap();
            serde_json::from_slice::<Value>(&r).unwrap()
        };
        // Initialize then explicitly notify. Release closure while notifying.
        let init = rpc(
            "initialize",
            json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"fixture","version":"1"}}),
            17,
        );
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
        drop(rpc);
        assert!(mcp
            .exchange(
                br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
                Instant::now() + Duration::from_secs(17)
            )
            .unwrap()
            .is_none());
        let mut call = |name: &str, args: Value, seconds: u64| {
            id += 1;
            let bytes=mcp.exchange(&as_bytes(&json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":args}})),Instant::now()+Duration::from_secs(seconds)).unwrap().unwrap();
            serde_json::from_slice::<Value>(&bytes).unwrap()
        };
        assert_eq!(
            call("tomoai_ask", json!({"input":prompt}), 17)["result"]["isError"],
            false
        );
        let result = |v: Value| {
            assert_eq!(v["result"]["isError"], false, "{v}");
            v["result"]["structuredContent"].clone()
        };
        let search = result(call(TOOL, json!({"operation":"search"}), 17));
        let page = search["receipt"]["candidates"][0]["page_id"]
            .as_u64()
            .unwrap();
        let leads = result(call(
            TOOL,
            json!({"operation":"source_links","page_id":page}),
            17,
        ));
        let html_id = leads["leads"][0]["lead_id"].as_u64().unwrap();
        let html = result(call(
            TOOL,
            json!({"operation":"acquire","lead_id":html_id}),
            70,
        ));
        assert_eq!(html["receipt"]["state"], "source_bytes_acquired");
        assert_eq!(
            html["numeric_envelope"]["schema"],
            "tomoai.agent-envelope-facts/1"
        );
        assert_eq!(
            html["numeric_envelope"]["facts"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v["mm"].as_i64().unwrap())
                .collect::<Vec<_>>(),
            vec![12000, 8000, 4500]
        );
        assert_eq!(html["raw_bytes_exposed"], false);
        let old_sha = html["numeric_envelope"]["ledger_sha256"]
            .as_str()
            .unwrap()
            .to_owned();
        let subs = result(call(
            TOOL,
            json!({"operation":"source_attachments","lead_id":html_id}),
            17,
        ));
        let ids = subs["leads"].as_array().unwrap();
        assert_eq!(ids.len(), 2);
        let pdf_id = ids.iter().find(|x| x["media"] == "pdf").unwrap()["lead_id"]
            .as_u64()
            .unwrap();
        let png_id = ids.iter().find(|x| x["media"] == "png").unwrap()["lead_id"]
            .as_u64()
            .unwrap();
        // A nonexistent ID and raw URL injection cannot select source.
        assert_eq!(
            call(TOOL, json!({"operation":"acquire","lead_id":64}), 70)["result"]["isError"],
            true
        );
        assert_eq!(
            call(
                TOOL,
                json!({"operation":"acquire","lead_id":pdf_id,"url":pdf_url}),
                70
            )["result"]["isError"],
            true
        );
        let second = result(call(
            TOOL,
            json!({"operation":"acquire","lead_id":pdf_id}),
            70,
        ));
        assert_eq!(second["receipt"]["state"], "source_bytes_acquired");
        assert_eq!(
            second["numeric_envelope"]["state"],
            "no_unambiguous_complete_reported_envelope"
        );
        let d = result(call(
            TOOL,
            json!({"operation":"derive_pdf","lead_id":pdf_id}),
            70,
        ));
        assert!(d["numeric_observations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["role"] == "portal_frame_count"
                && x["normalized_value"] == 4
                && x["measurement_verified"] == false
                && x["source_url"] == pdf_url));
        assert_eq!(d["actual_network_calls"], 0);
        assert_eq!(d["raw_bytes_exposed"], false);
        assert_eq!(
            d["numeric_envelope"]["state"],
            "no_unambiguous_complete_reported_envelope"
        );
        assert_eq!(d["execution_authorized"], false);
        let image_scope = result(call(
            TOOL,
            json!({"operation":"acquire","lead_id":png_id}),
            70,
        ));
        assert_eq!(
            image_scope["numeric_envelope"]["state"],
            "no_unambiguous_complete_reported_envelope"
        );
        let pic = result(call(
            TOOL,
            json!({"operation":"inspect_image","lead_id":png_id}),
            17,
        ));
        assert_eq!(pic["pixel_dimensions"]["value"], json!([80, 80]));
        assert_eq!(pic["view_role"], "unknown");
        assert_eq!(pic["building_identity"], "unknown");
        assert_eq!(pic["provider_egress_authorized"], false);
        assert_eq!(
            call(TOOL, json!({"operation":"acquire","lead_id":pdf_id}), 70)["result"]["isError"],
            true
        );
        drop(call);
        assert!(!mcp.has_numeric_envelope());
        let stale = crate::agent_numeric_binding::EnvelopeBinding {
            schema: "tomoai.bind-reported-envelope/1".into(),
            ledger_sha256: old_sha,
            axis_convention: "length_x_width_y_height_z_nominal".into(),
            fact_ids: [1, 2, 3],
        };
        assert_eq!(
            mcp.bind_numeric(Some(&stale), &json!({}))
                .unwrap_err()
                .message,
            "no same-run acquired nominal envelope"
        );
    }

    #[test]
    #[cfg(unix)]
    #[ignore = "real MCP and local PDF/image tools, synthetic inference and HTTP fixtures only"]
    fn agent_observes_real_mcp_attachments_without_preseeded_leads() {
        use std::os::unix::fs::PermissionsExt;
        let p = root();
        let _cleanup = Cleanup(p.clone());
        let prompt = "请根据公开资料把示例图书馆建成可编辑建筑，保留架空柱。";
        let source = "https://www.docomomo.fr/synthetic-gallery";
        let pdf_url = "https://www.docomomo.fr/synthetic/gallery-report.pdf";
        let png_url = "https://www.docomomo.fr/synthetic/gallery-view.png";
        fs::write(p.join("search"),as_bytes(&json!({"pages":[{"id":77,"key":"Example_Gallery","title":"Example Gallery","description":"Synthetic public candidate"}]}))).unwrap();
        fs::write(p.join("links"),as_bytes(&json!({"query":{"pages":[{"pageid":77,"title":"Example Gallery","extlinks":[{"url":source}]}]}}))).unwrap();
        fs::write(p.join("html"),format!("<html><body><p>The gallery is 12 m wide.</p><a href='{pdf_url}'>Report</a><a href='{png_url}'>Raster view</a></body></html>")).unwrap();
        let pdf = pdf_fixture();
        fs::write(p.join("pdf"), &pdf).unwrap();
        let mut png_bytes = Vec::new();
        {
            let mut e = png::Encoder::new(&mut png_bytes, 80, 80);
            e.set_color(png::ColorType::Rgb);
            e.set_depth(png::BitDepth::Eight);
            e.write_header()
                .unwrap()
                .write_image_data(&vec![120; 80 * 80 * 3])
                .unwrap();
        }
        fs::write(p.join("png"), &png_bytes).unwrap();
        // Executable fixture carrier deliberately serves only these authored local
        // responses. Its HTTP markers are simulated; the production process/receipt
        // parsing, same-run handle lookup, local files and real PDF tool are exercised.
        let shell = format!(
            r#"#!/bin/sh
case "$*" in
*prop=extlinks*) /bin/cat '{0}/links'; printf '\nTOMOAI_HTTP:200';;
*{1}*) /bin/cat '{0}/pdf'; printf '\nTOMOAI_HTTP:200\nTOMOAI_MEDIA:application/pdf';;
*{2}*) /bin/cat '{0}/png'; printf '\nTOMOAI_HTTP:200\nTOMOAI_MEDIA:image/png';;
*{3}*) /bin/cat '{0}/html'; printf '\nTOMOAI_HTTP:200\nTOMOAI_MEDIA:text/html';;
*/search/page*) /bin/cat '{0}/search'; printf '\nTOMOAI_HTTP:200';;
*) exit 63;;
esac
"#,
            p.display(),
            pdf_url,
            png_url,
            source
        );
        let carrier = p.join("synthetic-carrier");
        fs::write(&carrier, shell).unwrap();
        fs::set_permissions(&carrier, fs::Permissions::from_mode(0o700)).unwrap();
        let pin = crate::agent_loop::hash(&fs::read(&carrier).unwrap());
        let tool = PathBuf::from(std::env::var_os("TOMOAI_TEST_PDF_TOOL").unwrap());
        let tool_pin = std::env::var("TOMOAI_TEST_PDF_SHA").unwrap();
        let mut session = Session::bind(
            prompt,
            carrier,
            pin,
            p.clone(),
            Box::new(CatalogPublicAuthority),
        )
        .unwrap();
        session.bind_pdf_text_tool(tool, tool_pin).unwrap();

        use crate::agent_loop::{run_loop, End, Journal, LoopHost, PrepareTool, StopReason};
        struct H {
            mcp: crate::mcp::LocalAgentMcp,
            step: usize,
            pdf: Option<u64>,
            pic: Option<u64>,
            frame_sizes: Vec<usize>,
        }
        impl LoopHost for H {
            fn mcp(&mut self, f: &[u8], d: Instant) -> Result<Option<Vec<u8>>> {
                let v: Value = serde_json::from_slice(f).unwrap();
                let limit = if v["params"]["arguments"]["operation"] == "search" {
                    d.min(Instant::now() + Duration::from_secs(17))
                } else {
                    d
                };
                self.mcp.exchange(f, limit)
            }
            fn allow_provider_payload(&mut self, _: &[u8]) -> bool {
                true
            }
            fn infer(&mut self, f: &[u8], _: Instant, _: usize) -> Result<Vec<u8>> {
                self.frame_sizes.push(f.len());
                let v: Value = serde_json::from_slice(f).unwrap();
                let o = v["observations"].as_array().unwrap();
                let last = o
                    .last()
                    .map(|x| x["observation"].clone())
                    .unwrap_or(Value::Null);
                let call = |op: &str, id: Option<(&str, u64)>| {
                    let mut a = json!({"operation":op});
                    if let Some((k, n)) = id {
                        a[k] = json!(n);
                    }
                    json!({"type":"call","tool":"public_research","arguments":a})
                };
                let out =
                    match self.step {
                        0 => call("search", None),
                        1 => call(
                            "source_links",
                            Some((
                                "page_id",
                                last["candidates"][0]["page_id"].as_u64().unwrap(),
                            )),
                        ),
                        2 => call(
                            "acquire",
                            Some(("lead_id", last["leads"][0]["lead_id"].as_u64().unwrap())),
                        ),
                        3 => {
                            assert_eq!(last["state"], "source_bytes_acquired");
                            assert!(last["source_url"].as_str().unwrap().starts_with("https://"));
                            call(
                                "source_attachments",
                                Some(("lead_id", last["lead_id"].as_u64().unwrap())),
                            )
                        }
                        4 => {
                            let rows = last["leads"].as_array().unwrap();
                            self.pdf = rows
                                .iter()
                                .find(|x| x["media"] == "pdf")
                                .and_then(|x| x["lead_id"].as_u64());
                            self.pic = rows
                                .iter()
                                .find(|x| x["media"] == "png")
                                .and_then(|x| x["lead_id"].as_u64());
                            call("acquire", Some(("lead_id", self.pdf.unwrap())))
                        }
                        5 => {
                            assert_eq!(last["lead_id"], self.pdf.unwrap());
                            call("derive_pdf", Some(("lead_id", self.pdf.unwrap())))
                        }
                        6 => {
                            assert!(last["numeric_observations"].as_array().unwrap().iter().any(
                                |x| x["role"] == "portal_frame_count"
                                    && x["normalized_value"] == 4
                                    && x["measurement_verified"] == false
                                    && x["source_url"]
                                        .as_str()
                                        .unwrap()
                                        .ends_with("gallery-report.pdf")
                                    && x["original_source_sha256"].as_str().unwrap().len() == 64
                            ));
                            assert!(last.get("numeric_projection").is_none());
                            assert!(last.get("ledger_input_json").is_none());
                            call("acquire", Some(("lead_id", self.pic.unwrap())))
                        }
                        7 => call("inspect_image", Some(("lead_id", self.pic.unwrap()))),
                        8 => {
                            assert_eq!(last["pixel_dimensions"]["value"], json!([80, 80]));
                            assert_eq!(last["building_identity"], "unknown");
                            assert_eq!(last["epoch"], "unknown");
                            assert_eq!(last["view_role"], "unknown");
                            assert_eq!(last["provider_egress_authorized"], false);
                            json!({"type":"stop","reason":"need_user_choice"})
                        }
                        _ => panic!("unexpected extra simulated inference"),
                    };
                self.step += 1;
                Ok(as_bytes(&out))
            }
        }
        let mut host = H {
            mcp: crate::mcp::LocalAgentMcp::with_public_research(session),
            step: 0,
            pdf: None,
            pic: None,
            frame_sizes: vec![],
        };
        let mut j = Journal::default();
        let end = run_loop(
            &mut host,
            prompt,
            &PrepareTool::WITH_PUBLIC_RESEARCH,
            &mut j,
        )
        .unwrap();
        assert!(matches!(
            end,
            End::Stopped {
                reason: StopReason::NeedUserChoice
            }
        ));
        assert_eq!(host.step, 9);
        assert_eq!(j.provider_attempts, 9);
        assert_eq!(
            j.events
                .iter()
                .filter(|x| x["event"] == "public_research_observation")
                .count(),
            8
        );
        assert!(!j
            .events
            .iter()
            .any(|x| x["event"] == "same_call_prepared_receipt_selected"));
        assert_eq!(host.frame_sizes.len(), 9);
        assert!(host.frame_sizes.iter().all(|n| *n <= 64 * 1024));
        let sum: usize = host.frame_sizes.iter().sum();
        assert!(sum <= 256 * 1024);
        eprintln!(
            "simulated inference frame bytes {:?}, total={sum}",
            host.frame_sizes
        );
    }
}
