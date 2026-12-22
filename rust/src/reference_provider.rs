//! Provider-neutral perception lane for a recognized reference goal.
//! No HTTP, secret, provider selection or model invocation exists here.
//! The approved host owns sending exactly the prepared payload and selected
//! image bytes. Model reply only selects known plane/asset and pixel corners.
use crate::{
    ask::{ask, AskOutcome},
    facade_observation::review_facade,
    goal::GoalKind,
    request::strict_json_bounded,
    source_receipt::{parse_source_receipt, AcquisitionReceipt, ClaimState, SourceReceipt},
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
pub const MAX_OBSERVATION_BYTES: usize = 8 * 1024 * 1024;
const MAX_INPUT: usize = 256 * 1024;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    prompt: String,
    subject: String,
    source_receipts: Vec<String>,
    facts: Vec<Fact>,
    images: Vec<ImageSlot>,
    plane_slots: Vec<PlaneSlot>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Fact {
    id: String,
    source_id: String,
    claim_id: String,
    kind: Metric,
    value_mm: i64,
}
#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Metric {
    OriginX,
    OriginY,
    OriginZ,
    PlaneWidth,
    PlaneHeight,
    WallDepth,
    GlassInset,
    GlassThickness,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ImageSlot {
    id: String,
    source_id: String,
    image_sha256: String,
    rgb_sha256: String,
    width: usize,
    height: usize,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PlaneSlot {
    id: String,
    orientation: Orientation,
    image_ids: Vec<String>,
    layout_mode: LayoutMode,
    origin_refs: [String; 3],
    width_ref: String,
    height_ref: String,
    wall_depth_ref: String,
    glass_inset_ref: String,
    glass_thickness_ref: String,
}
#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum LayoutMode {
    Direct,
    Periodic,
}
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Orientation {
    NegativeY,
    PositiveX,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    schema: String,
    packet_json: String,
    reply_json: String,
    local_rgb_assets: Vec<LocalRgb>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalRgb {
    image_id: String,
    rgb_hex: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    schema: String,
    packet_sha256: String,
    status: ReplyStatus,
    observations: Vec<Observation>,
    gaps: Vec<String>,
}
#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum ReplyStatus {
    Observations,
    NeedsEvidence,
    Unsupported,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    image_id: String,
    plane_id: String,
    corners_px: [[f64; 2]; 4],
}
fn bad(x: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, x)
}
fn hash(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn valid_sha(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn key(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn small_text(s: &str, n: usize) -> bool {
    !s.trim().is_empty() && s.len() <= n && !s.chars().any(char::is_control)
}
fn named(v: &Value, fields: &[&str]) -> bool {
    v.is_object()
        && fields.iter().all(|k| {
            v[*k]
                .as_array()
                .is_some_and(|a| a.iter().all(Value::is_object))
        })
}
fn reply_schema() -> Value {
    fn closed(p: Value) -> Value {
        let req = p.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        json!({"type":"object","properties":p,"required":req,"additionalProperties":false})
    }
    let observation = closed(
        json!({"image_id":{"type":"string"},"plane_id":{"type":"string"},"corners_px":{"type":"array","minItems":4,"maxItems":4,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}}}}),
    );
    closed(
        json!({"schema":{"const":"tomoai.reference-perception-reply/1"},"packet_sha256":{"type":"string","pattern":"^[a-f0-9]{64}$"},"status":{"enum":["observations","needs_evidence","unsupported"]},"observations":{"type":"array","maxItems":2,"items":observation},"gaps":{"type":"array","maxItems":16,"items":{"type":"string","maxLength":256}}}),
    )
}
fn resolve(facts: &BTreeMap<&str, &Fact>, key: &str, kind: Metric) -> Result<i64> {
    let f = facts
        .get(key)
        .ok_or_else(|| bad("unknown numeric fact reference"))?;
    if f.kind != kind {
        return Err(bad("numeric fact role mismatch"));
    }
    let n = f.value_mm;
    if matches!(kind, Metric::OriginX | Metric::OriginY | Metric::OriginZ) {
        if n.unsigned_abs() > 100_000_000 {
            return Err(bad("origin cap"));
        }
    } else if !(1..=1_000_000).contains(&n) {
        return Err(bad("dimension cap"));
    }
    Ok(n)
}
fn upright(q: [[f64; 2]; 4]) -> bool {
    // Require an upright screen image, with named edges in the declared order.
    // Orientation is only plausible here, not proof of plane identity.
    q[0][1] + q[1][1] + 2.0 < q[2][1] + q[3][1] && q[0][0] + q[3][0] + 2.0 < q[1][0] + q[2][0]
}
fn plane_values(p: &PlaneSlot, f: &BTreeMap<&str, &Fact>) -> Result<Value> {
    let o = [
        resolve(f, &p.origin_refs[0], Metric::OriginX)?,
        resolve(f, &p.origin_refs[1], Metric::OriginY)?,
        resolve(f, &p.origin_refs[2], Metric::OriginZ)?,
    ];
    let w = resolve(f, &p.width_ref, Metric::PlaneWidth)?;
    let h = resolve(f, &p.height_ref, Metric::PlaneHeight)?;
    let t = resolve(f, &p.wall_depth_ref, Metric::WallDepth)?;
    let inset = resolve(f, &p.glass_inset_ref, Metric::GlassInset)?;
    let glass = resolve(f, &p.glass_thickness_ref, Metric::GlassThickness)?;
    if inset < t {
        return Err(bad("glass inset conflicts with wall depth"));
    }
    Ok(
        json!({"orientation":p.orientation,"origin_mm":o,"width_mm":w,"height_mm":h,"wall_depth_mm":t,"glass_inset_mm":inset,"glass_thickness_mm":glass}),
    )
}
fn packet(bytes: &[u8]) -> Result<(Request, Vec<SourceReceipt>, String)> {
    let v = strict_json_bounded(bytes, MAX_INPUT)
        .map_err(|_| bad("strict perception packet required"))?;
    if !named(&v, &["facts", "images", "plane_slots"]) {
        return Err(bad("named facts/images/planes required"));
    }
    let r: Request = serde_json::from_value(v).map_err(|_| bad("invalid perception packet"))?;
    if r.schema != "tomoai.reference-perception-packet/1"
        || !small_text(&r.subject, 256)
        || r.source_receipts.is_empty()
        || r.source_receipts.len() > 32
        || r.facts.len() > 128
        || r.images.is_empty()
        || r.images.len() > 2
        || r.plane_slots.is_empty()
        || r.plane_slots.len() > 2
    {
        return Err(bad("perception limits"));
    }
    match ask(&r.prompt).outcome {
        AskOutcome::GoalIntake { goal, .. }
            if goal.goal_kind == GoalKind::ReferenceReconstruction => {}
        _ => return Err(bad("recognized reference goal required")),
    }
    let sources = r
        .source_receipts
        .iter()
        .map(|s| parse_source_receipt(s))
        .collect::<Result<Vec<_>>>()?;
    let by_source = sources
        .iter()
        .map(|s| (s.source_id.as_str(), s))
        .collect::<BTreeMap<_, _>>();
    if by_source.len() != sources.len() {
        return Err(bad("duplicate source receipt"));
    }
    let mut ids = BTreeSet::new();
    let mut claim_bindings = BTreeSet::new();
    for f in &r.facts {
        if !key(&f.id)
            || !ids.insert(f.id.as_str())
            || !claim_bindings.insert((f.source_id.as_str(), f.claim_id.as_str()))
        {
            return Err(bad("duplicate fact"));
        }
        let s = by_source
            .get(f.source_id.as_str())
            .ok_or_else(|| bad("unknown fact source"))?;
        let c = s
            .claims
            .iter()
            .find(|c| c.claim_id == f.claim_id)
            .ok_or_else(|| bad("unknown source claim"))?;
        if !matches!(
            c.status,
            ClaimState::Reported
                | ClaimState::ObservedBytes
                | ClaimState::Derived
                | ClaimState::Assumed
        ) {
            return Err(bad("unknown/conflicting fact cannot bind"));
        }
        resolve(&BTreeMap::from([(f.id.as_str(), f)]), &f.id, f.kind)?;
    }
    let mut ids = BTreeSet::new();
    for img in &r.images {
        if !key(&img.id)
            || !ids.insert(img.id.as_str())
            || !valid_sha(&img.image_sha256)
            || !valid_sha(&img.rgb_sha256)
            || !(2..=1024).contains(&img.width)
            || !(2..=1024).contains(&img.height)
            || img.width * img.height > 300_000
        {
            return Err(bad("invalid image slot"));
        }
        let s = by_source
            .get(img.source_id.as_str())
            .ok_or_else(|| bad("unknown image source"))?;
        if !matches!(&s.acquisition,AcquisitionReceipt::Bytes{sha256,media_type,..} if sha256==&img.image_sha256 && matches!(media_type.as_str(),"image/png"|"image/jpeg"))
        {
            return Err(bad("image slot does not bind declared source bytes"));
        }
    }
    let f = r
        .facts
        .iter()
        .map(|f| (f.id.as_str(), f))
        .collect::<BTreeMap<_, _>>();
    let mut ids = BTreeSet::new();
    for p in &r.plane_slots {
        if !key(&p.id)
            || !ids.insert(p.id.as_str())
            || p.image_ids.is_empty()
            || p.image_ids.len() > 2
            || p.image_ids.iter().collect::<BTreeSet<_>>().len() != p.image_ids.len()
            || p.image_ids
                .iter()
                .any(|id| !r.images.iter().any(|i| i.id == *id))
        {
            return Err(bad("duplicate plane"));
        }
        plane_values(p, &f)?;
    }
    Ok((r, sources, hash(bytes)))
}
pub fn prepare_perception(bytes: &[u8]) -> Result<Value> {
    let (r, sources, digest) = packet(bytes)?;
    Ok(
        json!({"schema":"tomoai.reference-perception-input/1","packet_sha256":digest,"prompt":r.prompt,"subject":r.subject,
 "declared_sources":sources.iter().map(|s|json!({"source_id":s.source_id,"title":s.title,"claims":s.claims})).collect::<Vec<_>>(),
 "numeric_facts":r.facts,"numeric_values_are_host_declared_not_verified_source_transcriptions":true,"image_slots":r.images,"plane_slots":r.plane_slots,
 "instructions":"Report only visible planar facade corner hypotheses (top-left, top-right, bottom-right, bottom-left in source image pixel coordinates). Select frozen image and plane IDs. Do not invent dimensions, source IDs, model commands or geometry. If occluded, ambiguous or no scale/plane correspondence, report needs_evidence. Do not claim survey precision.",
 "response_schema":reply_schema(),"requires_explicit_host_disclosure_approval":true,"image_bytes_not_in_payload":true,"actual_model_calls":0,"actual_network_calls":0,"execution_authorized":false}),
    )
}
pub fn review_perception(bytes: &[u8]) -> Result<Value> {
    review_with_basis(bytes, "provider_image_plane_estimate")
}
fn review_with_basis(bytes: &[u8], basis: &str) -> Result<Value> {
    let v = strict_json_bounded(bytes, MAX_OBSERVATION_BYTES)
        .map_err(|_| bad("strict perception review required"))?;
    if !named(&v, &["local_rgb_assets"]) {
        return Err(bad("named local RGB assets required"));
    }
    let request: Review = serde_json::from_value(v).map_err(|_| bad("invalid review"))?;
    if request.schema != "tomoai.reference-perception-review/1"
        || request.reply_json.len() > 32768
        || request.local_rgb_assets.len() > 2
    {
        return Err(bad("review limits"));
    }
    let (r, _, digest) = packet(request.packet_json.as_bytes())?;
    let value = strict_json_bounded(request.reply_json.as_bytes(), 32768)
        .map_err(|_| bad("strict provider reply required"))?;
    if !named(&value, &["observations"]) {
        return Err(bad("named observations required"));
    }
    let reply: Reply = serde_json::from_value(value).map_err(|_| bad("invalid provider reply"))?;
    if reply.schema != "tomoai.reference-perception-reply/1"
        || reply.packet_sha256 != digest
        || reply.observations.len() > 2
        || reply.gaps.len() > 16
        || reply.gaps.iter().any(|x| !small_text(x, 256))
        || (reply.status != ReplyStatus::Observations && !reply.observations.is_empty())
        || (reply.status == ReplyStatus::Observations && reply.observations.is_empty())
        || (reply.status != ReplyStatus::Observations && reply.gaps.is_empty())
        || (reply.observations.len() < r.plane_slots.len() && reply.gaps.is_empty())
    {
        return Err(bad("provider reply digest or status mismatch"));
    }
    let mut seen = BTreeSet::new();
    let mut assets = BTreeMap::new();
    for a in &request.local_rgb_assets {
        if !r.images.iter().any(|i| i.id == a.image_id)
            || assets
                .insert(a.image_id.as_str(), a.rgb_hex.as_str())
                .is_some()
        {
            return Err(bad("unknown or duplicate local RGB asset"));
        }
    }
    let facts = r
        .facts
        .iter()
        .map(|f| (f.id.as_str(), f))
        .collect::<BTreeMap<_, _>>();
    let mut facades = Vec::new();
    let mut reports = Vec::new();
    let mut proposals: Vec<&Observation> = Vec::new();
    for o in &reply.observations {
        if !seen.insert(o.plane_id.as_str()) {
            return Err(bad("duplicate plane proposal"));
        }
        let img = r
            .images
            .iter()
            .find(|i| i.id == o.image_id)
            .ok_or_else(|| bad("provider named unknown image"))?;
        let plane = r
            .plane_slots
            .iter()
            .find(|p| p.id == o.plane_id)
            .ok_or_else(|| bad("provider named unknown plane"))?;
        if !plane.image_ids.contains(&o.image_id) || !upright(o.corners_px) {
            return Err(bad("unbound image/plane or non-upright corner sequence"));
        }
        if proposals
            .iter()
            .any(|other| other.image_id == o.image_id && other.corners_px == o.corners_px)
        {
            return Err(bad("identical pixel plane proposed for different facade"));
        }
        proposals.push(o);
        let rgb = assets
            .get(img.id.as_str())
            .ok_or_else(|| bad("local image bytes required"))?;
        let f = plane_values(plane, &facts)?;
        // Rectification policy is program-chosen, not provider-supplied raw
        // commands. Plane dimensions come exclusively from frozen numeric facts.
        let long = f["width_mm"].as_i64().unwrap();
        let ht = f["height_mm"].as_i64().unwrap();
        let rw = ((long * 300 / ht).clamp(32, 800)) as usize;
        let req = json!({"schema":"tomoai.facade-observation/1","source_image_sha256":img.image_sha256,"rgb_sha256":img.rgb_sha256,
     "width":img.width,"height":img.height,"rgb_hex":rgb,"calibration":{"corners_px":o.corners_px,"rectified_width":rw,"rectified_height":300,"basis":basis},"facade":f,
     "dark_luma_max":75,"min_region_pixels":12,"periodic_grid":plane.layout_mode == LayoutMode::Periodic,"include_repeated_hypotheses":false});
        let report = review_facade(req.to_string().as_bytes())?;
        reports.push(json!({"plane_id":plane.id,"image_id":img.id,"candidate_region_count":report["candidate_region_count"],"assembly_state":report["assembly_state"],
     "provider_calibration_is_estimate":basis=="provider_image_plane_estimate","local_calibration_is_estimate":basis=="local_image_plane_estimate","decoded_rgb_identity_verified":report["decoded_rgb_bytes_verified"],"original_encoded_image_identity_verified":false,"encoded_to_rgb_binding_verified":false}));
        facades.push(req);
    }
    Ok(
        json!({"schema":"tomoai.reference-perception-reviewed/1","packet_sha256":digest,"reply_sha256":hash(request.reply_json.as_bytes()),"status":match reply.status{ReplyStatus::Observations=>"reviewed_candidates",ReplyStatus::NeedsEvidence=>"needs_evidence",ReplyStatus::Unsupported=>"unsupported"},
  "facade_evidence":facades,"observation_reports":reports,"gaps":reply.gaps,"caller_supplied_reply_not_authenticated_as_live_model":true,"numeric_values_are_host_declared_not_verified_source_transcriptions":true,"actual_model_calls":0,"actual_network_calls":0,"execution_authorized":false,"requires_review_before_use":true,"facade_evidence_contains_local_rgb_do_not_forward":true,"review_scope_is_atomic":true}),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalReview {
    schema: String,
    packet_json: String,
    image_id: String,
    rgb_hex: String,
    screen_left_plane_id: String,
    screen_right_plane_id: String,
}
/// Image corner hypotheses come directly from the local algorithm, not a
/// handwritten provider reply. World plane assignment/scale remains evidence.
pub fn review_local_perception(bytes: &[u8]) -> Result<Value> {
    let value = strict_json_bounded(bytes, MAX_OBSERVATION_BYTES)
        .map_err(|_| bad("local perception review JSON"))?;
    if !value.is_object() {
        return Err(bad("named local review required"));
    }
    let r: LocalReview = serde_json::from_value(value).map_err(|_| bad("invalid local review"))?;
    if r.schema != "tomoai.local-reference-perception/1"
        || r.screen_left_plane_id == r.screen_right_plane_id
    {
        return Err(bad("distinct bound planes required"));
    }
    let (p, _, digest) = packet(r.packet_json.as_bytes())?;
    let image = p
        .images
        .iter()
        .find(|i| i.id == r.image_id)
        .ok_or_else(|| bad("unknown local image"))?;
    if p.plane_slots.len() != 2
        || [&r.screen_left_plane_id, &r.screen_right_plane_id]
            .iter()
            .any(|id| {
                !p.plane_slots
                    .iter()
                    .any(|s| s.id.as_str() == id.as_str() && s.image_ids.contains(&r.image_id))
            })
    {
        return Err(bad("unknown image/plane mapping"));
    }
    let input = json!({"schema":"tomoai.local-facade-plane-image/1","width":image.width,"height":image.height,"rgb_sha256":image.rgb_sha256,"rgb_hex":r.rgb_hex});
    let local = crate::local_facade_planes::estimate_planes(input.to_string().as_bytes())?;
    if local["state"] != "candidate_only" {
        return Ok(
            json!({"schema":"tomoai.local-reference-perception-reviewed/1","status":"needs_evidence","local_plane_review":local,"actual_model_calls":0,"execution_authorized":false}),
        );
    }
    let reply = json!({"schema":"tomoai.reference-perception-reply/1","packet_sha256":digest,"status":"observations","observations":[
        {"image_id":r.image_id,"plane_id":r.screen_left_plane_id,"corners_px":local["planes"][0]["corners_px"]},
        {"image_id":r.image_id,"plane_id":r.screen_right_plane_id,"corners_px":local["planes"][1]["corners_px"]}],"gaps":[]});
    let review = json!({"schema":"tomoai.reference-perception-review/1","packet_json":r.packet_json,"reply_json":reply.to_string(),"local_rgb_assets":[{"image_id":r.image_id,"rgb_hex":r.rgb_hex}]});
    let mut result =
        review_with_basis(review.to_string().as_bytes(), "local_image_plane_estimate")?;
    result["schema"] = json!("tomoai.local-reference-perception-reviewed/1");
    result["local_plane_review"] = local;
    result["observation_origin"] = json!("actual_local_pixel_algorithm");
    Ok(result)
}
