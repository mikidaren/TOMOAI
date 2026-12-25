//! Host-only observation orchestration. Trust belongs to the owning host,
//! not a JSON field, checksum, fabricated signature, or model-supplied ID.
use crate::{
    reference_provider::prepare_perception,
    request::strict_json_bounded,
    source_receipt::{parse_source_receipt, verify_supplied_bytes, AcquisitionReceipt, ByteCheck},
    types::{ErrorCode, Fault, Result},
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
#[path = "reference_qualitative_vision.rs"]
mod qualitative;
pub use qualitative::{
    prepare_qualitative_public_browser_screenshot, prepare_qualitative_public_image,
    BrowserCaptureBinding, QualitativeImageBinding, QualitativePublicImage,
    ReviewedPublicBrowserScreenshot,
};
pub(crate) use qualitative::{
    prepare_qualitative_public_browser_screenshot_v2, prepare_qualitative_public_image_v2,
};
pub(crate) fn qualitative_reply_issue(
    prepared: &PreparedHostPerception,
    raw: &[u8],
) -> Option<&'static str> {
    match strict_json_bounded(raw, prepared.manifest().budget.max_reply_bytes) {
        Ok(v) => qualitative::reply_issue(prepared, &v),
        Err(_) => Some("invalid_json_or_size"),
    }
}
pub(crate) fn retained_qualitative_observation_v2(v: &serde_json::Value) -> bool {
    qualitative::retained_v2_observation_issue(v).is_none() && v["status"] == "observations"
}
const MAX_ASSET_BYTES: usize = 4 * 1024 * 1024;
const MAX_REPLY_BYTES: usize = 32 * 1024;
const APPROVAL_TTL: Duration = Duration::from_secs(120);
fn fault(code: ErrorCode, s: &str) -> Fault {
    Fault::new(code, s)
}
fn bad(s: &str) -> Fault {
    fault(ErrorCode::InvalidIntent, s)
}
fn sha(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn text(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control)
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BackendMode {
    NoEgressLocal,
    PublicOnlyRemote,
    SimulatedFixture,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BackendIdentity {
    pub mode: BackendMode,
    pub adapter_id: String,
    pub model_id: String,
    pub configuration_epoch: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DisclosureClass {
    Private,
    PublicApprovedByHost,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InferenceBudget {
    pub timeout_ms: u64,
    pub max_reply_bytes: usize,
    pub max_output_tokens: u32,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AssetIdentity {
    pub image_id: String,
    pub sha256: String,
    pub bytes: usize,
    pub media_type: String,
    pub disclosure_class: DisclosureClass,
}
/// Trusted asset resolver input. Byte identity is checked, not codec/EXIF/RGB.
pub struct HostAsset {
    pub image_id: String,
    pub encoded_bytes: Vec<u8>,
    pub disclosure_class: DisclosureClass,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DisclosureManifest {
    pub protocol: &'static str,
    pub host_epoch: u64,
    pub backend: BackendIdentity,
    pub budget: InferenceBudget,
    pub packet_sha256: String,
    pub payload_sha256: String,
    pub packet_class: DisclosureClass,
    pub assets: Vec<AssetIdentity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub qualitative_image: Option<QualitativeImageBinding>,
}
pub struct PreparedHostPerception {
    manifest: DisclosureManifest,
    disclosure_sha256: String,
    payload: Vec<u8>,
    assets: Vec<HostAsset>,
}
impl PreparedHostPerception {
    pub fn manifest(&self) -> &DisclosureManifest {
        &self.manifest
    }
    pub fn disclosure_sha256(&self) -> &str {
        &self.disclosure_sha256
    }
    pub fn payload(&self) -> &[u8] {
        &self.payload
    }
    pub fn assets(&self) -> &[HostAsset] {
        &self.assets
    }
}
/// The embedding host, not these declarations, enforces privacy and egress.
pub fn prepare_host_perception(
    packet: &[u8],
    packet_class: DisclosureClass,
    mut assets: Vec<HostAsset>,
    backend: BackendIdentity,
    host_epoch: u64,
    budget: InferenceBudget,
) -> Result<PreparedHostPerception> {
    if !(100..=60_000).contains(&budget.timeout_ms)
        || !(1..=MAX_REPLY_BYTES).contains(&budget.max_reply_bytes)
        || !(1..=4096).contains(&budget.max_output_tokens)
    {
        return Err(fault(
            ErrorCode::LimitExceeded,
            "unsupported perception budget",
        ));
    }
    if !text(&backend.adapter_id, 128)
        || !text(&backend.model_id, 128)
        || backend.configuration_epoch == 0
        || host_epoch == 0
    {
        return Err(bad("missing host/backend binding"));
    }
    if backend.mode == BackendMode::PublicOnlyRemote
        && (packet_class != DisclosureClass::PublicApprovedByHost
            || assets
                .iter()
                .any(|a| a.disclosure_class != DisclosureClass::PublicApprovedByHost))
    {
        return Err(fault(
            ErrorCode::Unsupported,
            "private perception input cannot be sent remotely",
        ));
    }
    if !(1..=2).contains(&assets.len())
        || assets
            .iter()
            .any(|a| a.encoded_bytes.is_empty() || a.encoded_bytes.len() > MAX_ASSET_BYTES)
    {
        return Err(fault(
            ErrorCode::LimitExceeded,
            "perception image batch exceeds bounds",
        ));
    }
    let prepared = prepare_perception(packet)?;
    let wire =
        strict_json_bounded(packet, 256 * 1024).map_err(|_| bad("invalid perception packet"))?;
    let sources = wire["source_receipts"]
        .as_array()
        .ok_or_else(|| bad("missing source receipts"))?
        .iter()
        .map(|s| parse_source_receipt(s.as_str().ok_or_else(|| bad("invalid source receipt"))?))
        .collect::<Result<Vec<_>>>()?;
    let slots = prepared["image_slots"]
        .as_array()
        .ok_or_else(|| bad("missing image slots"))?;
    if slots.len() != assets.len() {
        return Err(bad("supplied image slots differ from prepared payload"));
    }
    let mut ordered = Vec::with_capacity(slots.len());
    let mut identities = Vec::with_capacity(slots.len());
    for slot in slots {
        let id = slot["id"].as_str().ok_or_else(|| bad("invalid image ID"))?;
        let i = assets
            .iter()
            .position(|a| a.image_id == id)
            .ok_or_else(|| bad("missing bound image bytes"))?;
        let a = assets.remove(i);
        let source_id = slot["source_id"]
            .as_str()
            .ok_or_else(|| bad("missing image source"))?;
        let s = sources
            .iter()
            .find(|s| s.source_id == source_id)
            .ok_or_else(|| bad("unknown source receipt"))?;
        if verify_supplied_bytes(s, Some(&a.encoded_bytes))? != ByteCheck::ByteIdentityMatches {
            return Err(bad("image source byte match required"));
        }
        let AcquisitionReceipt::Bytes { media_type, .. } = &s.acquisition else {
            return Err(bad("image bytes receipt required"));
        };
        let digest = sha(&a.encoded_bytes);
        if slot["image_sha256"].as_str() != Some(digest.as_str()) {
            return Err(bad("image input changed"));
        }
        identities.push(AssetIdentity {
            image_id: a.image_id.clone(),
            sha256: digest,
            bytes: a.encoded_bytes.len(),
            media_type: media_type.clone(),
            disclosure_class: a.disclosure_class,
        });
        ordered.push(a);
    }
    if !assets.is_empty() {
        return Err(bad("unbound image bytes"));
    }
    let payload =
        serde_json::to_vec(&prepared).map_err(|_| bad("perception payload encoding failed"))?;
    let manifest = DisclosureManifest {
        protocol: "tomoai.reference-perception-disclosure/1",
        host_epoch,
        backend,
        budget,
        packet_sha256: sha(packet),
        payload_sha256: sha(&payload),
        packet_class,
        assets: identities,
        qualitative_image: None,
    };
    let disclosure_sha256 =
        sha(&serde_json::to_vec(&manifest)
            .map_err(|_| bad("perception manifest encoding failed"))?);
    Ok(PreparedHostPerception {
        manifest,
        disclosure_sha256,
        payload,
        assets: ordered,
    })
}
/// The callback is a trusted host UI consent boundary, not an untrusted DTO.
pub fn approve_host_perception(
    prepared: PreparedHostPerception,
    owner_confirm: impl FnOnce(&PreparedHostPerception) -> bool,
) -> Result<PerceptionApproval> {
    if !owner_confirm(&prepared) {
        return Err(fault(
            ErrorCode::WriteNotAuthorized,
            "perception disclosure not approved",
        ));
    }
    Ok(PerceptionApproval {
        once: Some(prepared),
        approved_at: Instant::now(),
    })
}
pub struct PerceptionApproval {
    once: Option<PreparedHostPerception>,
    approved_at: Instant,
}
pub enum TransportOutcome {
    Reply {
        reply_bytes: Vec<u8>,
        adapter_ref: Option<String>,
        output_tokens: Option<u32>,
    },
    Refused,
    Unknown,
}
/// Trusted adapter enforces actual connection, egress/privacy and in-flight
/// budget; this synchronous core checks return state, not network itself.
pub trait ReferencePerceptionTransport {
    fn identity(&self) -> BackendIdentity;
    fn propose_once(&mut self, request: &PreparedHostPerception) -> TransportOutcome;
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HostAttemptState {
    ReplyReceived,
    Refused,
    UnknownNoReplay,
    InvalidReply,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HostPerceptionReceipt {
    pub schema: &'static str,
    pub backend: BackendIdentity,
    pub host_epoch: u64,
    pub packet_sha256: String,
    pub disclosure_sha256: String,
    pub elapsed_ms: u128,
    pub state: HostAttemptState,
    pub attempts: u8,
    pub simulated: bool,
    pub adapter_ref: Option<String>,
    pub reply_sha256: Option<String>,
    pub output_tokens: Option<u32>,
    pub retry_allowed: bool,
    pub execution_authorized: bool,
    // Host trait and checksum alone do not authenticate actual provider calls.
    pub authenticates_live_provider: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub qualitative_image: Option<QualitativeImageBinding>,
}
pub struct HostPerceptionResult {
    observed_assets: Vec<AssetIdentity>,
    receipt: HostPerceptionReceipt,
    reply: Option<Vec<u8>>,
}
impl HostPerceptionResult {
    pub(crate) fn matches_observed_image(&self, image_id: &str, sha: &str) -> bool {
        self.reply.is_some()
            && self
                .observed_assets
                .iter()
                .any(|a| a.image_id == image_id && a.sha256 == sha)
    }
    pub fn receipt(&self) -> &HostPerceptionReceipt {
        &self.receipt
    }
    /// Still untrusted content, pass to local review with original packet/RGB.
    pub fn reply(&self) -> Option<&[u8]> {
        self.reply.as_deref()
    }
}
pub fn call_host_perception(
    approval: &mut PerceptionApproval,
    current_host_epoch: u64,
    transport: &mut impl ReferencePerceptionTransport,
) -> Result<HostPerceptionResult> {
    let prepared = approval
        .once
        .take()
        .ok_or_else(|| fault(ErrorCode::Stale, "perception approval already consumed"))?;
    let m = prepared.manifest();
    if approval.approved_at.elapsed() > APPROVAL_TTL
        || current_host_epoch != m.host_epoch
        || transport.identity() != m.backend
    {
        return Err(fault(
            ErrorCode::Stale,
            "perception owner, scope or backend changed",
        ));
    }
    let start = Instant::now();
    let actual = transport.propose_once(&prepared);
    let elapsed = start.elapsed();
    let mut receipt = HostPerceptionReceipt {
        schema: "tomoai.host-perception-receipt/1",
        backend: m.backend.clone(),
        host_epoch: m.host_epoch,
        packet_sha256: m.packet_sha256.clone(),
        disclosure_sha256: prepared.disclosure_sha256().into(),
        elapsed_ms: elapsed.as_millis(),
        state: HostAttemptState::UnknownNoReplay,
        attempts: 1,
        simulated: m.backend.mode == BackendMode::SimulatedFixture,
        adapter_ref: None,
        reply_sha256: None,
        output_tokens: None,
        retry_allowed: false,
        execution_authorized: false,
        authenticates_live_provider: false,
        qualitative_image: m.qualitative_image.clone(),
    };
    let mut reply = None;
    if elapsed <= Duration::from_millis(m.budget.timeout_ms) && transport.identity() == m.backend {
        match actual {
            TransportOutcome::Unknown => {}
            TransportOutcome::Refused => receipt.state = HostAttemptState::Refused,
            TransportOutcome::Reply {
                reply_bytes,
                adapter_ref,
                output_tokens,
            } => {
                receipt.state = HostAttemptState::InvalidReply;
                receipt.adapter_ref = adapter_ref.filter(|s| text(s, 128));
                receipt.output_tokens = output_tokens;
                if !reply_bytes.is_empty() && reply_bytes.len() <= m.budget.max_reply_bytes {
                    receipt.reply_sha256 = Some(sha(&reply_bytes));
                    if output_tokens.is_none_or(|n| n <= m.budget.max_output_tokens)
                        && strict_json_bounded(&reply_bytes, m.budget.max_reply_bytes).is_ok_and(
                            |v| {
                                if qualitative::is_protocol(m.protocol) {
                                    qualitative::valid_reply(&prepared, &v)
                                } else {
                                    v.is_object()
                                        && v["schema"] == "tomoai.reference-perception-reply/1"
                                        && v["packet_sha256"].as_str()
                                            == Some(m.packet_sha256.as_str())
                                }
                            },
                        )
                    {
                        receipt.state = HostAttemptState::ReplyReceived;
                        reply = Some(reply_bytes);
                    }
                }
            }
        }
    }
    Ok(HostPerceptionResult {
        observed_assets: m.assets.clone(),
        receipt,
        reply,
    })
}
