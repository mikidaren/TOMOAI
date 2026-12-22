//! Trusted local operator replay: original bytes in fixed slots, never URLs to fetch.
use crate::{
    agent_loop::{
        hash, ReferenceObservationAdmission, ReferenceObservationWitness, ReferenceViewCue,
        ReferenceViewRole, ReviewedReferenceView,
    },
    reference_identity::{
        resolve_identity, IdentityRequest, IdentityResponse, IdentityTransport,
        IdentityTransportFailure as Fail, PageCandidate, MAX_IDENTITY_RESPONSE_BYTES,
    },
    reference_subject_scope::bind_identity_candidate,
    request::strict_json_bounded,
    source_receipt::{verify_supplied_bytes, SourceLocation, SourceReceipt},
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{fs, io::Read, path::Path, time::Instant};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplaySlot {
    endpoint: String,
    params: Vec<(String, String)>,
    sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    schema: String,
    prompt: String,
    page: PageCandidate,
    property: String,
    component: Option<String>,
    wiki: [ReplaySlot; 3],
    registry: SourceReceipt,
    publication: SourceReceipt,
    view_image: SourceReceipt,
    artist_view: View,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Face {
    Front,
    End,
    Oblique,
    Roof,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Cue {
    AsymmetricOpenings,
    RecessedBays,
    CircularMass,
    SteppedSilhouette,
    ContrastingPanels,
    FlatRoofProjection,
    PrimaryColorAccents,
    ExteriorBalcony,
    TwoStoreyVolume,
    HorizontalBandWindows,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct View {
    /// Trusted local operator identifies the publication locator and exact pictured building.
    locator: String,
    reviewed_epoch: String,
    exact_subject_qid: String,
    publication_subject_label: String,
    view_role: Face,
    cues: Vec<Cue>,
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn bounded(root: &Path, name: &str, n: usize) -> Result<Vec<u8>> {
    let p = root.join(name);
    if !fs::symlink_metadata(&p).is_ok_and(|m| m.is_file() && m.len() <= n as u64) {
        return Err(bad(
            "required local reference input file missing or oversized",
        ));
    }
    let mut v = Vec::new();
    fs::File::open(p)
        .and_then(|f| f.take((n + 1) as u64).read_to_end(&mut v))
        .map_err(|_| bad("local reference input read"))?;
    if v.len() > n {
        return Err(bad("local reference input byte budget"));
    }
    Ok(v)
}
struct Replay<'a> {
    rows: &'a [ReplaySlot; 3],
    bodies: [Vec<u8>; 3],
    next: usize,
}
impl IdentityTransport for Replay<'_> {
    fn get(
        &mut self,
        r: &IdentityRequest,
        deadline: Instant,
    ) -> std::result::Result<IdentityResponse, Fail> {
        if Instant::now() >= deadline {
            return Err(Fail::Timeout);
        }
        let x = self.rows.get(self.next).ok_or(Fail::Unavailable)?;
        let p = r.params();
        if x.endpoint != r.endpoint()
            || p.len() != x.params.len()
            || !p
                .iter()
                .zip(&x.params)
                .all(|((k, v), (rk, rv))| *k == rk.as_str() && v == rv)
            || hash(&self.bodies[self.next]) != x.sha256
        {
            return Err(Fail::Unavailable);
        }
        let body = std::mem::take(&mut self.bodies[self.next]);
        self.next += 1;
        // Offline replay of saved response bytes, not a call/HTTP receipt.
        Ok(IdentityResponse {
            http_status: 200,
            body,
        })
    }
}
pub struct LocalReviewedReference {
    pub(super) admission: ReferenceObservationAdmission,
    pub(super) prompt: String,
    pub(super) run_sha: String,
    pub(super) review_digest: String,
    pub(super) model: &'static str,
    pub(super) receipt: Value,
}
impl LocalReviewedReference {
    pub fn receipt(&self) -> &Value {
        &self.receipt
    }
    pub fn prompt(&self) -> &str {
        &self.prompt
    }
    pub fn approved_digest(&self) -> &str {
        &self.review_digest
    }
}
fn public_record(receipt: &SourceReceipt, data: &[u8]) -> Result<()> {
    if !matches!(&receipt.source, SourceLocation::PublicHttps { .. }) {
        return Err(bad(
            "original published source and image require public HTTPS citations",
        ));
    }
    verify_supplied_bytes(receipt, Some(data))?;
    Ok(())
}
fn plain(x: &str) -> bool {
    !x.trim().is_empty() && x.len() <= 160 && !x.chars().any(char::is_control)
}
pub fn review_local_reference(root: &Path, model: &str) -> Result<LocalReviewedReference> {
    let model = super::FREE_MODELS
        .into_iter()
        .find(|m| *m == model)
        .ok_or_else(|| bad("select one exact free-only OpenCode model"))?;
    if !root.is_absolute() || !fs::symlink_metadata(root).is_ok_and(|m| m.is_dir()) {
        return Err(bad("explicit trusted local input directory required"));
    }
    let raw = bounded(root, "manifest.json", 16384)?;
    let v =
        strict_json_bounded(&raw, 16384).map_err(|_| bad("strict reference review manifest"))?;
    let x: Input =
        serde_json::from_value(v).map_err(|_| bad("unknown or invalid reference review fields"))?;
    if x.schema != "tomoai.opencode-reviewed-reference/1"
        || !plain(&x.artist_view.locator)
        || !plain(&x.artist_view.reviewed_epoch)
        || x.prompt.len() > 8192
    {
        return Err(bad(
            "supported manifest, local publication locator and reviewed view epoch required",
        ));
    }
    let mut replay = Replay {
        rows: &x.wiki,
        bodies: [
            bounded(root, "wiki-page.json", MAX_IDENTITY_RESPONSE_BYTES)?,
            bounded(root, "wiki-classes.json", MAX_IDENTITY_RESPONSE_BYTES)?,
            bounded(root, "wiki-entity.json", MAX_IDENTITY_RESPONSE_BYTES)?,
        ],
        next: 0,
    };
    let report = resolve_identity(&[x.page], &mut replay)?;
    let candidate = report
        .candidates
        .first()
        .filter(|c| c.qid.as_deref() == Some(x.artist_view.exact_subject_qid.as_str()))
        .ok_or_else(|| bad("reviewed subject differs from selected identity candidate"))?;
    if replay.next != 3 {
        return Err(bad(
            "three exact original Wikimedia response captures required",
        ));
    }
    let report_sha =
        hash(&serde_json::to_vec(&report).map_err(|_| bad("identity replay encoding"))?);
    let registry = bounded(root, "registry.json", 256 * 1024)?;
    let subject = bind_identity_candidate(
        candidate,
        &report_sha,
        &hash(x.prompt.as_bytes()),
        &x.property,
        x.component.as_deref(),
        &x.registry,
        &registry,
    )?;
    let publication = bounded(root, "publication.bin", 1024 * 1024)?;
    let asset = bounded(root, "view-image.bin", 4 * 1024 * 1024)?;
    public_record(&x.publication, &publication)?;
    public_record(&x.view_image, &asset)?;
    if hash(&publication) == hash(&asset) || hash(&publication) == hash(&registry) {
        return Err(bad(
            "distinct original publication evidence required beyond registry and image bytes",
        ));
    }
    // This v1 admits only UTF-8 documentary pages which explicitly contain the
    // reviewed subject label and exact public asset citation; no HTML is rendered
    // and no URL is resolved. Human review remains necessary for image meaning.
    let page = std::str::from_utf8(&publication)
        .map_err(|_| bad("publication must be exact UTF-8 documentary bytes"))?;
    let SourceLocation::PublicHttps { url: image_url } = &x.view_image.source else {
        return Err(bad("public reviewed image URL required"));
    };
    if !plain(&x.artist_view.publication_subject_label)
        || !page.contains(&x.artist_view.publication_subject_label)
        || !page.contains(image_url.as_str())
    {
        return Err(bad(
            "publication bytes must explicitly name reviewed subject and quote the exact image URL",
        ));
    }
    let view_role = match x.artist_view.view_role {
        Face::Front => ReferenceViewRole::Front,
        Face::End => ReferenceViewRole::End,
        Face::Oblique => ReferenceViewRole::Oblique,
        Face::Roof => ReferenceViewRole::Roof,
    };
    let cues = x
        .artist_view
        .cues
        .iter()
        .map(|x| match x {
            Cue::AsymmetricOpenings => ReferenceViewCue::AsymmetricOpenings,
            Cue::RecessedBays => ReferenceViewCue::RecessedBays,
            Cue::CircularMass => ReferenceViewCue::CircularMass,
            Cue::SteppedSilhouette => ReferenceViewCue::SteppedSilhouette,
            Cue::ContrastingPanels => ReferenceViewCue::ContrastingPanels,
            Cue::FlatRoofProjection => ReferenceViewCue::FlatRoofProjection,
            Cue::PrimaryColorAccents => ReferenceViewCue::PrimaryColorAccents,
            Cue::ExteriorBalcony => ReferenceViewCue::ExteriorBalcony,
            Cue::TwoStoreyVolume => ReferenceViewCue::TwoStoreyVolume,
            Cue::HorizontalBandWindows => ReferenceViewCue::HorizontalBandWindows,
        })
        .collect::<Vec<_>>();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| bad("host run clock"))?
        .as_nanos();
    let run_sha = hash(format!("p26-host:{}:{now}", std::process::id()).as_bytes());
    let admission = ReferenceObservationAdmission::admit(
        &x.prompt,
        &run_sha,
        1,
        &subject,
        ReviewedReferenceView {
            subject_scope_sha256: &subject.fingerprint(),
            view_role,
            cues: &cues,
            source: &x.view_image,
            image_bytes: &asset,
            observation: ReferenceObservationWitness::LocalReview,
        },
    )?;
    let projection = admission.operator_projection();
    // Deliberately exclude browser paths, volatile replay timing and run nonce from the reproducible approval.
    // The manifest itself pins original file digests, the reviewer selection, and the entire prompt.
    let payload = json!({"schema":"tomoai.opencode-reviewed-disclosure/1","model":model,
        "manifest_sha256":hash(&raw),"approved_prompt":x.prompt,"approved_projection":projection});
    let review_digest = hash(&serde_json::to_vec(&payload).map_err(|_| bad("review encoding"))?);
    let receipt = json!({"schema":"tomoai.opencode-reference-local-review/1","review_sha256":review_digest,
        "preview":payload,"local_only":true,"network_calls":0,"provider_calls":0,"asset_egress_authorized":false,
        "reviewer_attestation_based":true,"registry_alone_sufficient":false,"building_measurement_verified":false,
        "source_rights_verified":false,"execution_authorized":false,"transmission_authorized":false});
    Ok(LocalReviewedReference {
        admission,
        prompt: x.prompt,
        run_sha,
        review_digest,
        model,
        receipt,
    })
}
