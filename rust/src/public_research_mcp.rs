//! Scoped public-reference research for one original user goal.
//! URLs/receipts are process-local, not model-provided capabilities.
use crate::{
    public_source_acquisition::{prepare_source_acquisition, run_source_acquisition},
    reference_public_discovery::{
        prepare_commons_images, prepare_public_discovery, prepare_public_source_links,
        run_commons_images, run_public_discovery, run_public_source_links,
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
    CommonsImages,
    AcquireCommonsImage {
        page_id: u64,
    },
}
pub fn schema() -> Value {
    json!({"oneOf":[{"type":"object","properties":{"operation":{"const":"search"}},"required":["operation"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"discover_authority"},"provider":{"enum":["unesco","crossref"]}},"required":["operation","provider"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"fetch_catalog_record"},"lead_id":{"type":"integer","minimum":1,"maximum":5}},"required":["operation","lead_id"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"source_links"},"page_id":{"type":"integer","minimum":1,"maximum":9007199254740991u64}},"required":["operation","page_id"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"describe_building"},"page_id":{"type":"integer","minimum":1,"maximum":9007199254740991u64}},"required":["operation","page_id"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"identity_media"},"page_id":{"type":"integer","minimum":1,"maximum":9007199254740991u64}},"required":["operation","page_id"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"verify_registry"},"page_id":{"type":"integer","minimum":1,"maximum":9007199254740991u64}},"required":["operation","page_id"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"acquire"},"lead_id":{"type":"integer","minimum":1,"maximum":50}}, "required":["operation","lead_id"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"commons_images"}},"required":["operation"],"additionalProperties":false},{"type":"object","properties":{"operation":{"const":"acquire_commons_image"},"page_id":{"type":"integer","minimum":1,"maximum":9007199254740991u64}},"required":["operation","page_id"],"additionalProperties":false}]})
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

pub struct Session {
    base: Vec<u8>,
    original_sha: String,
    armed: bool,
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
    acquire_attempted: bool,
    search_report: Option<Value>,
    identity_report: Option<crate::reference_identity::IdentityReport>,
    registry_attempted: bool,
    category_attempted: bool,
    summary_attempted: bool,
    subject_scope: Option<crate::reference_subject_scope::SubjectScope>,
    links: BTreeMap<u16, Value>,
    commons_attempted: bool,
    commons_acquire_attempted: bool,
    commons_rows: BTreeMap<u64, Value>,
    commons_sha: Option<String>,
    admitted_image: Option<(Value, Value, PathBuf)>,
    envelope_facts: Option<crate::agent_numeric_binding::EnvelopeFacts>,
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
            acquire_attempted: false,
            search_report: None,
            identity_report: None,
            registry_attempted: false,
            category_attempted: false,
            summary_attempted: false,
            subject_scope: None,
            links: BTreeMap::new(),
            commons_attempted: false,
            commons_acquire_attempted: false,
            commons_rows: BTreeMap::new(),
            commons_sha: None,
            admitted_image: None,
            envelope_facts: None,
        })
    }
    pub(crate) fn arm(&mut self, prompt: &str) -> Result<()> {
        if self.armed || crate::agent_loop::hash(prompt.as_bytes()) != self.original_sha {
            return Err(denied("public scope is bound to one exact original prompt"));
        }
        self.armed = true;
        Ok(())
    }
    /// Process-local admitted Commons original. The model cannot pass a path.
    pub(crate) fn admitted_image(&self) -> Result<Option<(Vec<u8>, Value)>> {
        let Some((lead, receipt, dir)) = &self.admitted_image else {
            return Ok(None);
        };
        let mut check = crate::commons_image::recheck_image(lead, receipt, dir)?;
        check["source_id"] = receipt["source_receipt"]["sourceId"].clone();
        check["media_type"] = lead["mime"].clone();
        let bytes = crate::public_source_acquisition::bounded_file(
            &dir.join("source.bin"),
            4 * 1024 * 1024,
        )?;
        if check["encoded_sha256"] != crate::agent_loop::hash(&bytes) {
            return Err(bad("admitted photo bytes changed"));
        }
        Ok(Some((bytes, check)))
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
    pub fn call(&mut self, b: &[u8], deadline: Instant) -> Result<Value> {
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
            Some("acquire") => &["operation", "lead_id"][..],
            Some("commons_images") => &["operation"][..],
            Some("acquire_commons_image") => &["operation", "page_id"][..],
            _ => return Err(bad("unknown public research operation")),
        };
        if row.len() != fields.len() || !fields.iter().all(|k| row.contains_key(*k)) {
            return Err(bad("unknown or missing public research action field"));
        }
        match serde_json::from_value(v).map_err(|_| bad("unknown public research action"))? {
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
                if self.category_attempted || self.commons_acquire_attempted {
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
                            .is_some();
                        leads.push(json!({"lead_id":id,"host":item["host"],"path_hint":path_hint,"catalog_profile_hint":supported,"candidate_only":true}));
                    }
                }
                Ok(
                    json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"source_links","receipt":r,"leads":leads,"execution_authorized":false,"metadata_untrusted":true}),
                )
            }
            Action::CommonsImages => {
                if self.commons_attempted {
                    return Err(bad("Commons metadata search already consumed"));
                }
                let prep = prepare_commons_images(&self.base)?;
                ensure_time(deadline, 15)?;
                let approved = self.grant(Phase::CommonsImages, &prep)?;
                ensure_time(deadline, 15)?;
                self.commons_attempted = true;
                let r = run_commons_images(&self.base, &self.curl, &self.curl_sha, &approved)?;
                if r["state"] == "image_candidates"
                    && r["disclosure_sha256"] == approved
                    && r["verified_http_successes"] == 1
                {
                    self.commons_rows.clear();
                    self.commons_sha = r["response_sha256"].as_str().map(str::to_owned);
                    for v in r["leads"].as_array().into_iter().flatten() {
                        if let Some(id) = v["page_id"].as_u64() {
                            self.commons_rows.insert(id, v.clone());
                        }
                    }
                }
                Ok(
                    json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"commons_images","receipt":r,"execution_authorized":false,"metadata_untrusted":true}),
                )
            }
            Action::AcquireCommonsImage { page_id } => {
                if self.commons_acquire_attempted {
                    return Err(bad("Commons image acquisition already consumed"));
                }
                let lead = self
                    .commons_rows
                    .get(&page_id)
                    .ok_or_else(|| bad("file not in actual current Commons results"))?
                    .clone();
                let req = crate::commons_image::request_for_verified_metadata(&lead)?;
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
                self.commons_acquire_attempted = true;
                let dest = self.root.join(format!("commons-{page_id}"));
                let r = run_source_acquisition(&b, &self.curl, &self.curl_sha, &approved, &dest)?;
                let mut checked = crate::commons_image::recheck_image(&lead, &r, &dest)?;
                checked["source_id"] = r["source_receipt"]["sourceId"].clone();
                self.admitted_image = Some((lead.clone(), r.clone(), dest));
                Ok(
                    json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"acquire_commons_image","receipt":r,"local_image":checked,"execution_authorized":false,"raw_bytes_exposed":false,"rights_or_authority_verified":false}),
                )
            }
            Action::Acquire { lead_id } => {
                if self.acquire_attempted {
                    return Err(bad("source acquisition already consumed"));
                }
                let url = self
                    .links
                    .get(&lead_id)
                    .and_then(|v| v["url"].as_str())
                    .ok_or_else(|| bad("unknown source lead for this run"))?
                    .to_owned();
                let source_id = format!("research-source-{lead_id}");
                let Some(req) = self.authority.bind_source(&url, &source_id) else {
                    return Ok(
                        json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"acquire","state":"citation_only_not_admitted_for_local_retrieval","lead_id":lead_id,"actual_network_calls":0,"execution_authorized":false}),
                    );
                };
                if req["url"] != url || req["source_id"] != source_id {
                    return Err(bad("host source binding differs from discovered source"));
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
                self.acquire_attempted = true;
                let dest = self.root.join("public-research-source");
                let r = run_source_acquisition(&b, &self.curl, &self.curl_sha, &approved, &dest)?;
                if r["state"] == "source_bytes_acquired"
                    && r["verified_http_successes"] == 1
                    && r["disclosure_sha256"] == approved
                    && r["extraction_state"] == "bounded_lexical_text_derived"
                {
                    let subject = format!("goal-{}", &self.original_sha[..16]);
                    let matching_bytes = crate::public_source_acquisition::bounded_file(
                        &dest.join("source.bin"),
                        16 * 1024 * 1024,
                    )
                    .ok()
                    .is_some_and(|b| {
                        r["source_receipt"]["acquisition"]["sha256"] == crate::agent_loop::hash(&b)
                    }) && crate::public_source_acquisition::bounded_file(
                        &dest.join("derived-text.txt"),
                        16 * 1024 * 1024,
                    )
                    .ok()
                    .is_some_and(|b| r["derived"]["sha256"] == crate::agent_loop::hash(&b));
                    self.envelope_facts = if matching_bytes {
                        crate::agent_numeric_binding::EnvelopeFacts::load_acquired(
                            &self.root,
                            "public-research-source",
                            &subject,
                        )
                        .ok()
                    } else {
                        None
                    };
                }
                let numeric_envelope = self.envelope_facts.as_ref().map(|f| f.summary()).unwrap_or_else(||json!({"state":"no_unambiguous_complete_reported_envelope","numeric_dimensions_bound":false,"survey_verified":false,"execution_authorized":false}));
                Ok(
                    json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"acquire","receipt":r,"numeric_envelope":numeric_envelope,"lead_id":lead_id,"execution_authorized":false,"raw_bytes_exposed":false,"rights_or_authority_verified":false}),
                )
            }
        }
    }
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
            "www.fondationlecorbusier.fr" => "fondation_le_corbusier",
            "www.docomomo.fr" => "docomomo_france",
            "zenodo.org" => "zenodo",
            "blogs.loc.gov" => "library_of_congress",
            "riunet.upv.es" => "upv_repository",
            "gdocu.upv.es" => "upv_editorial",
            "www.pop.culture.gouv.fr" => "french_culture_registry",
            "lecorbusier-worldheritage.org" => "world_heritage_le_corbusier",
            "www.archdaily.com" => "arch_daily",
            "images.adsttc.com" => "arch_daily_images",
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
